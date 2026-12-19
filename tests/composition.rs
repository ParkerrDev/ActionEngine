use actionshellengine::{
    act::Plan,
    actions::Store,
    batch::{Batch, Host, Node, Receipt},
    engine::Result,
};
use serde_json::{Value, json};

#[derive(Default)]
struct Mock {
    allow: bool,
    available: bool,
    calls: u8,
    fail_at: Option<u8>,
}
impl Host for Mock {
    fn available(&self, _: &str) -> bool {
        self.available
    }
    fn authorize(&mut self, preview: &Value) -> bool {
        self.allow && preview.pointer("/0/effects/steps/0/shell").is_some()
    }
    fn cancelled(&self) -> bool {
        false
    }
    fn dispatch(&mut self, _: &Plan) -> Result<Receipt> {
        self.calls = self.calls.saturating_add(1);
        Ok(Receipt {
            output: json!(self.calls),
            checked: self.fail_at != Some(self.calls),
        })
    }
}

#[test]
fn validate_before_effects_and_stop_on_first_unverified_result()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let (store, errors) = Store::parse(
        "mark\n  say mark the page\n  need helper\n  run helper\n  call local read {}\n  check helper --check\n  undo helper --undo\n",
    );
    assert!(errors.is_empty(), "{errors:?}");
    let action = store.actions.first().ok_or("no plan")?.clone();
    let node = |times, when| Node {
        plan: Plan {
            action: action.clone(),
            vars: vec![],
        },
        times,
        when,
    };
    let seq = || {
        Batch::compile(vec![
            node(1, None),
            node(2, Some((0, json!(1)))),
            node(1, Some((1, json!(2)))),
        ])
    };
    assert!(Batch::compile(vec![node(1, Some((0, json!(true))))]).is_err());
    assert!(Batch::compile(vec![node(9, None)]).is_err());
    let mut host = Mock::default();
    assert!(seq()?.execute(&mut host).is_err());
    host.available = true;
    assert!(seq()?.execute(&mut host).is_err());
    assert_eq!(host.calls, 0);
    host.allow = true;
    assert_eq!(
        seq()?.execute(&mut host)?,
        vec![Some(json!(1)), Some(json!(3)), None]
    );
    host.calls = 0;
    host.fail_at = Some(2);
    assert!(seq()?.execute(&mut host).is_err());
    assert_eq!(host.calls, 2);
    Ok(())
}
