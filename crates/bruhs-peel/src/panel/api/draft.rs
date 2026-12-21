use super::*;

#[derive(Default)]
pub(super) struct Draft {
    pub request: ApiRequest,
    pub headers: String,
    pub values: String,
    pub secrets: String,
    pub dirty: bool,
}

pub(super) enum Plan {
    Replace(Option<ApiRequest>),
    Import(String),
    Credential {
        key: String,
        value: SecretText,
        review: bool,
    },
    Send(String),
    Save(String),
    Decision(Box<ApiProposal>),
    Attach(String),
}

impl Draft {
    pub(super) fn change(&mut self, part: Part, field: Field, text: String) {
        match field {
            Field::Name => self.request.name = text,
            Field::Method => self.request.method = text,
            Field::Url => self.request.url = text,
            Field::Content => match part {
                Part::Headers => self.headers = text,
                Part::Body => self.request.body = text,
                Part::Values => self.values = text,
                Part::Secrets => self.secrets = text,
            },
            _ => return,
        }
        self.dirty = true;
    }
    fn parse(&self) -> Result<(ApiRequest, ApiEnvironment), String> {
        let mut request = self.request.clone();
        request.method = request.method.trim().to_ascii_uppercase();
        request.headers = parse_headers(&self.headers)?;
        let env = ApiEnvironment {
            values: parse_values(&self.values)?,
            secrets: parse_values(&self.secrets)?,
        };
        if request.name.trim().is_empty() || review_text(&request.name) != request.name {
            return Err("Use a visible request name.".into());
        }
        if !valid_method(&request.method) {
            return Err("Choose GET, POST, PUT, PATCH, DELETE, HEAD or OPTIONS.".into());
        }
        if env.values.keys().any(|k| env.secrets.contains_key(k)) {
            return Err("Give ordinary values and keychain references separate names.".into());
        }
        if serde_json::to_vec(&(&request, &env))
            .map_err(|_| "Invalid request.")?
            .len()
            > PAYLOAD_BYTES
        {
            return Err("The request and environment exceed 32 KiB.".into());
        }
        if env
            .secrets
            .values()
            .any(|name| name.is_empty() || review_text(name) != *name)
        {
            return Err("Enter a visible keychain name for each reference.".into());
        }
        let expand = |key: &str| {
            if env.secrets.contains_key(key) {
                Ok("[keychain]".into())
            } else {
                env.values
                    .get(key)
                    .cloned()
                    .ok_or_else(|| format!("Define the variable {key} before continuing."))
            }
        };
        template(&request.body, expand)?;
        for header in &request.headers {
            let mut keychain = false;
            template(&header.value, |key| {
                keychain |= env.secrets.contains_key(key);
                expand(key)
            })?;
            if sensitive_header(&header.name) && !keychain {
                return Err(
                    "Sensitive headers need a keychain reference. Use {{name}} for its value."
                        .into(),
                );
            }
        }
        Ok((request, env))
    }
    pub(super) fn collection(
        &self,
        snapshot: Option<&ApiCollectionSnapshot>,
    ) -> Result<ApiCollection, String> {
        let mut collection = snapshot
            .ok_or("Load the collection before saving.")?
            .collection
            .clone();
        let (request, environment) = self.parse()?;
        destination(&request, &environment)?;
        collection.requests.retain(|r| r.id != request.id);
        collection.requests.push(request);
        collection.environment = environment;
        if serde_json::to_vec(&collection)
            .map_err(|_| "Invalid API collection.")?
            .len()
            > PAYLOAD_BYTES
        {
            return Err("The project API collection exceeds 32 KiB.".into());
        }
        Ok(collection)
    }
    fn execution(&self, project: &str) -> Result<ApiExecution, String> {
        let (request, environment) = self.parse()?;
        Ok(ApiExecution {
            project_path: project.into(),
            request_id: Uuid::new_v4(),
            request,
            environment,
        })
    }
}

fn destination(r: &ApiRequest, env: &ApiEnvironment) -> Result<String, String> {
    let expanded = template(&r.url, |key| {
        if env.secrets.contains_key(key) {
            return Err("Use keychain references only in headers or the body.".into());
        }
        env.values
            .get(key)
            .cloned()
            .ok_or_else(|| format!("Define the variable {key} before sending."))
    })?;
    let url = url::Url::parse(&expanded).map_err(|_| "Enter a complete HTTP or HTTPS URL.")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("Use an HTTP or HTTPS URL without credentials or a fragment.".into());
    }
    Ok(url.to_string())
}

impl Client {
    pub(super) fn prepare(&self, event: Edit) -> Result<Plan, String> {
        match event {
            Edit::Save => {
                let collection = self.draft.collection(self.snapshot.as_ref())?;
                let request = collection.requests.last().ok_or(STALE)?;
                let text = format!(
                    "Save to {COLLECTION_FILE} in this project. Ordinary values are stored as plain text for the entire collection.\n\n{}\n\n{}\n{} {}\n{}\n\n{}\n\nVariables\n{}\n\nKeychain references\n{}",
                    review_text(&self.project),
                    request.name,
                    request.method,
                    review_text(&request.url),
                    format_headers(&request.headers),
                    review_text(&request.body),
                    format_values(&collection.environment.values),
                    format_values(&collection.environment.secrets),
                );
                Ok(Plan::Save(
                    text.lines().map(review_text).collect::<Vec<_>>().join("\n"),
                ))
            }
            Edit::Send => {
                let (request, environment) = self.draft.parse()?;
                let destination = destination(&request, &environment)?;
                let proposal = ApiProposal {
                    id: request.id,
                    project_path: self.project.clone(),
                    thread_id: "Manual request".into(),
                    destination,
                    request,
                    environment,
                    state: ApiProposalState::Pending,
                };
                let text = api_approval_review(&proposal);
                if text.contains("[Review error:") {
                    return Err("Check the variables in your headers and body.".into());
                }
                Ok(Plan::Send(text))
            }
            Edit::Attach => {
                response_attachment(self.response.as_ref().ok_or(STALE)?).map(Plan::Attach)
            }
            _ => Err(STALE.into()),
        }
    }

    pub(super) fn modal(
        &mut self,
        event: Edit,
        writable: bool,
        cx: &mut Context<Action>,
    ) -> Option<Command> {
        self.error = None;
        let plan = self.plan.as_mut()?;
        if matches!(event, Edit::Dismiss) {
            self.plan = None;
            self.navigate(self.tab, cx);
            return None;
        }
        if !writable {
            return None;
        }
        match (plan, event) {
            (Plan::Import(curl), Edit::Text(Field::Curl, value)) => *curl = value,
            (
                Plan::Credential {
                    key, review: false, ..
                },
                Edit::Text(Field::Credential, text),
            ) => *key = text,
            (
                Plan::Credential {
                    value,
                    review: false,
                    ..
                },
                Edit::Secret(secret),
            ) => *value = secret,
            (Plan::Credential { key, value, review }, Edit::Confirm) if !*review => {
                if key.trim().is_empty()
                    || value.is_empty()
                    || review_text(key) != *key
                    || key.len() + value.expose().len() > PAYLOAD_BYTES
                {
                    self.error =
                        Some("Enter a visible credential name and value within 32 KiB.".into());
                } else {
                    *review = true;
                    cx.focus("api-dismiss");
                }
            }
            (Plan::Import(curl), Edit::Confirm) => match import_curl(curl) {
                Ok(request) => {
                    self.plan = None;
                    self.choose(request, true, cx);
                    self.notice = Some(
                        "Imported into this draft. Check headers and variables before sending."
                            .into(),
                    );
                }
                Err(error) => self.error = Some(error),
            },
            (Plan::Replace(_), Edit::Confirm) => {
                let Some(Plan::Replace(request)) = self.plan.take() else {
                    return None;
                };
                if let Some(request) = request {
                    self.choose(request, false, cx);
                } else {
                    return Some(Command::Load);
                }
            }
            (
                Plan::Send(_) | Plan::Save(_) | Plan::Credential { .. } | Plan::Decision(_),
                choice @ (Edit::Confirm | Edit::Decline),
            ) => {
                if matches!(choice, Edit::Decline) && !matches!(self.plan, Some(Plan::Decision(_)))
                {
                    return None;
                }
                let cmd = match self.plan.take()? {
                    Plan::Send(_) => Command::Execute(self.draft.execution(&self.project).ok()?),
                    Plan::Save(_) => Command::Save(SaveApiCollection {
                        project_path: self.project.clone(),
                        expected_revision: self.snapshot.as_ref()?.revision.clone(),
                        collection: self.draft.collection(self.snapshot.as_ref()).ok()?,
                    }),
                    Plan::Credential { key, value, .. } => Command::Credential { name: key, value },
                    Plan::Decision(p) => Command::Decide(ApiProposalDecision {
                        project_path: self.project.clone(),
                        id: p.id,
                        approve: matches!(choice, Edit::Confirm),
                    }),
                    _ => return None,
                };
                return Some(cmd);
            }
            _ => {}
        }
        None
    }
}
