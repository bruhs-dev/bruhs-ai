use super::{DesktopTaskTurn, Message, TurnState};
use crate::views::workspace::tests::thread_menu_workspace;

#[gpui::test]
fn saved_task_links_hold_the_chat_until_the_host_acknowledges_deletion(
    cx: &mut gpui::TestAppContext,
) {
    let (ws, cx, id, _) = thread_menu_workspace(cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.desktop_task_links.insert(
            id.clone(),
            [("weekly".into(), "Weekly review".into())].into(),
        );
        ws.request_thread_delete(&id, window, cx);
    });
    super::super::tests::click_prompt_button(cx, 1);
    cx.run_until_parked();
    ws.update_in(cx,|ws,_,cx| {
            assert!(ws.threads.iter().any(|thread|thread.id==id));
            let panel=ws.reactive_automations.read(cx);
            assert!(matches!(panel.sent_for_test().last(), Some(bruhs_models::reactive::ReactiveCommand::DeleteTaskThread {thread_id,linked_tasks})
                if thread_id.as_str()==id && linked_tasks.contains("weekly")));
            let snapshot=ws.snapshot(cx);
            assert_eq!(snapshot.desktop_task_links[&id]["weekly"],"Weekly review");
        });
}

#[gpui::test]
fn scheduled_reply_replay_preserves_order_and_the_latest_interactive_session(
    cx: &mut gpui::TestAppContext,
) {
    let (ws, cx, id, _) = thread_menu_workspace(cx);
    ws.update_in(cx,|ws,_,cx| {
            let chat=ws.threads.iter().find(|t|t.id==id).unwrap().chat.clone();
            let model=chat.read(cx).model_id.clone();
            chat.update(cx,|chat,_| {
                let mut answer=Message::assistant_streaming(300,Some(model.clone()));
                answer.content="Later answer".into();
                answer.completed_at_ms=Some(400);
                answer.state=TurnState::Finished;
                chat.messages=vec![Message::user("Later question"),answer];
                chat.session_id=Some("later-session".into());
            });
            let target=|seq:i64,time:i64| serde_json::from_value::<DesktopTaskTurn>(serde_json::json!({
                "sequence":seq,"title":"Build review","model":model,
                "run":{"id":format!("run-{seq}"),"agent_id":id,"status":"completed","prompt":"Check build",
                       "thread_id":id,"created_at":time,"updated_at":time+10,"not_before":time,
                       "result":"Build passed","session_id": if seq==1 {Some("earlier-session")} else {None}}
            })).unwrap();
            let key=format!("fixture/{id}");
            for _ in 0..2 { assert_eq!(ws.apply_scheduled_replies(&id,&key,vec![target(1,100)],cx),Some(1)); }
            let c=chat.read(cx);
            assert_eq!(c.messages.iter().map(|m|m.content.as_str()).collect::<Vec<_>>(),
                       ["Build review\n\nCheck build","Build passed","Later question","Later answer"]);
            assert_eq!(c.session_id.as_deref(),Some("later-session"));
            chat.update(cx,|c,_|c.is_streaming=true);
            assert_eq!(ws.apply_scheduled_replies(&id,&key,vec![target(2,500)],cx),None);
            chat.update(cx,|c,_|c.is_streaming=false);
            assert_eq!(ws.apply_scheduled_replies(&id,&key,vec![target(2,500)],cx),Some(2));
            let c=chat.read(cx);
            assert!(c.session_id.is_none());
            assert!(c.import_context.as_deref().is_some_and(|context| context.contains("Later question") && context.contains("Build passed")));
            let snapshot=ws.snapshot(cx);
            assert_eq!(snapshot.desktop_task_cursors[&key],2);
            assert_eq!(snapshot.threads.iter().find(|t|t.id==id).unwrap().messages.len(),6);
        });
}
