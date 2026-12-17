use super::*;
use bruhs_peel::companion::question::files::Transfer;

pub(super) async fn transfer<T: Transport>(
    client: &HostClient<T>,
    validate: &(impl Fn(&Host) -> Result<(), Failure> + Sync),
    request: Transfer,
) -> Result<(), Failure> {
    let host = client.host();
    validate(host)?;
    let before = authorize(client).await?;
    if !before.scopes.contains(&MobileScope::Prompt) {
        return Err(Failure::Access);
    }
    validate(host)?;
    let page = client
        .thread(&request.thread, None)
        .await
        .map_err(classify)?;
    let Some(q) = page.question.filter(|q| {
        q == &request.review
            && q.can_attach
            && !q.responding
            && q.questions
                .get(request.index)
                .is_some_and(|item| item.allow_custom)
    }) else {
        return Err(Failure::Unavailable);
    };
    if page.thread.id != request.thread {
        return Err(Failure::Unavailable);
    }
    validate(host)?;
    let current = authorize(client).await?;
    if current.id != before.id || !current.scopes.contains(&MobileScope::Prompt) {
        return Err(Failure::Access);
    }
    validate(host)?;
    let data = request.file.map(|file| (file.name, file.bytes));
    let result = client
        .question_file(&request.thread, &q, request.index, request.id, data)
        .await;
    validate(host)?;
    result.map_err(classify)
}
