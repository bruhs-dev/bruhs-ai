use super::*;
#[test]
fn stretched_hesitations_collapse_to_the_same_sound() {
    assert_eq!(
        without_fillers("Ummm, so uhhhh the plan, hmmm, works.", Some("en"), ""),
        "so the plan, works."
    );
}

#[test]
fn a_trailing_hesitation_leaves_the_sentence_punctuation_behind() {
    assert_eq!(
        without_fillers("I think so, hmm.", Some("en-US"), ""),
        "I think so."
    );
    assert_eq!(without_fillers("Hmm. Okay", Some("en"), ""), "Okay");
}

#[test]
fn words_that_look_like_hesitations_stay_in_the_language_that_uses_them() {
    assert_eq!(
        without_fillers("Er kommt um acht, ähm, nach Hause.", Some("de_AT"), ""),
        "Er kommt um acht, nach Hause."
    );
    assert_eq!(
        without_fillers("Comprei um carro, ahn, ontem.", Some("pt-BR"), ""),
        "Comprei um carro, ontem."
    );
    assert_eq!(
        without_fillers("To err is human, erm, they say.", Some("en"), ""),
        "To err is human, they say."
    );
}

#[test]
fn units_acronyms_contractions_and_backchannels_are_not_hesitations() {
    assert_eq!(
        without_fillers("Use a 5 mm bit, UH said uh-huh, um's fine", Some("en"), ""),
        "Use a 5 mm bit, UH said uh-huh, um's fine"
    );
    assert_eq!(
        without_fillers("Эм, длина 5 мм, хммм, верно", Some("ru"), ""),
        "длина 5 мм, верно"
    );
    assert_eq!(
        without_fillers(
            "Euh, bonjour hmm.\n\nEuh attends, euh salut",
            Some("fr"),
            "euh attends"
        ),
        "bonjour.\n\nEuh attends, salut"
    );
}

#[test]
fn without_a_language_only_sounds_that_are_no_word_anywhere_go() {
    assert_eq!(
        without_fillers("Uhm, um carro, mmm, ehm.", None, ""),
        "um carro."
    );
}

#[test]
fn a_quoted_or_labelled_hesitation_is_deliberate_text_and_stays() {
    assert_eq!(
        without_fillers("He said \"hmm.\" Note: um, (uh) later", Some("en"), ""),
        "He said \"hmm.\" Note: um, (uh) later"
    );
}

#[test]
fn the_correction_cue_survives_for_the_correction_step() {
    assert_eq!(
        without_fillers("um, um actually, uh it works", Some("en"), "um actually"),
        "um actually, it works"
    );
}

#[test]
fn cloud_vocabulary_reserves_project_terms_and_limits_the_combined_list() {
    let mut personal = VoiceDictionary::default();
    for index in 0..100 {
        personal.add(&format!("Personal {index}"), None).unwrap();
    }
    let mut project = VoiceDictionary::default();
    project.add("Montréal", None).unwrap();
    project.add("Montreal", Some("Montréal")).unwrap();
    let words = VoiceDictionary::preferred_terms(
        &[&project, &personal],
        &["Montre\u{301}al", "montreal", "Project Name"],
    );
    assert_eq!(&words[..2], ["Project Name", "Montréal"]);
    assert_eq!(words.len(), 100);
}

#[test]
fn project_aliases_override_device_spellings_without_rewriting_substrings() {
    let mut device = VoiceDictionary::default();
    device.add("Bruhs, C++, New York", None).unwrap();
    device.add("brews", Some("Bruhs")).unwrap();
    let mut project = VoiceDictionary::default();
    project.add("BRUHS", None).unwrap();
    project.add("brews", Some("BRUHS")).unwrap();
    assert_eq!(
        device.apply(Some(&project), "brews in new york, cold brewski and c++."),
        "BRUHS in New York, cold brewski and C++."
    );
    assert_eq!(device.apply(None, "brews"), "Bruhs");
    assert_eq!(
        VoiceDictionary::preferred_terms(
            &[&project, &device],
            &["sorry", "BReWs", " NY   office "]
        ),
        ["sorry", "NY office", "BRUHS", "C++", "New York"]
    );
}
