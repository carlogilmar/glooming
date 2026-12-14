//! The answers, pinned — `IMPLEMENTATION_PLAN.md` §12's table, against
//! `tests/fixtures/shop` (the dummy project `mockup/ask.html` answers from).
//! If an answer here drifts from the mockup, this fails first.

use super::complete::analyze;
use super::*;
use crate::model::tests::shop;

fn short(i: &Item) -> String {
    match i {
        Item::Site(s) => {
            let who = if s.out {
                format!("{}.{}/{}", s.target.module, s.target.fun, s.target.arity)
            } else {
                let c = s.caller.as_ref().expect("a caller");
                format!("{}.{}/{}", s.module, c.name, c.arity)
            };
            let hop = if s.hop > 1 { format!(" (hop {})", s.hop) } else { String::new() };
            format!("{who} @{}:{}{hop}", s.rel.trim_start_matches("lib/"), s.line)
        }
        Item::Module(m) => {
            let how = m.how.map(|h| format!(" ({})", serde_json::to_string(&h).unwrap().trim_matches('"'))).unwrap_or_default();
            let n = m.count.map(|c| format!(" x{c}")).unwrap_or_default();
            format!("{}{how}{n}", m.module)
        }
        Item::Fn(f) => format!("{}.{}/{}", f.module, f.name, f.arity),
    }
}

fn ask(m: &ProjectModel, q: &str) -> Vec<String> {
    let a = run(m, q);
    assert_eq!(a.status, "ok", "{q}: {:?}", a.error);
    let mut v: Vec<String> = a.items.iter().map(short).collect();
    v.sort();
    v
}

fn sorted(v: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = v.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

fn error(m: &ProjectModel, q: &str) -> String {
    let a = run(m, q);
    assert_eq!(a.status, "error", "{q} should fail");
    a.error.unwrap().message
}

#[test]
fn who_calls_charge() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "MyApp.Billing.charge/2 |> called_by()"),
        sorted(&[
            "MyApp.Checkout.complete/1 @my_app/checkout.ex:7",
            "MyApp.Subscriptions.Renewal.renew/1 @my_app/subscriptions/renewal.ex:8",
            "MyApp.Workers.RetryCharge.perform/1 @my_app/workers/retry_charge.ex:10",
            "MyAppWeb.InvoiceController.pay/2 @my_app_web/controllers/invoice_controller.ex:9",
        ])
    );
}

#[test]
fn who_calls_charge_three_hops_out() {
    let (_d, m) = shop(false);
    let a = run(&m, "MyApp.Billing.charge/2 |> called_by(depth: 3)");
    assert_eq!(a.depth, 3);
    let mut v: Vec<String> = a.items.iter().map(short).collect();
    v.sort();
    assert_eq!(
        v,
        sorted(&[
            "MyApp.Checkout.complete/1 @my_app/checkout.ex:7",
            "MyApp.Subscriptions.Renewal.renew/1 @my_app/subscriptions/renewal.ex:8",
            "MyApp.Workers.RetryCharge.perform/1 @my_app/workers/retry_charge.ex:10",
            "MyAppWeb.InvoiceController.pay/2 @my_app_web/controllers/invoice_controller.ex:9",
            "MyApp.Subscriptions.Scheduler.renew_due/1 @my_app/subscriptions/scheduler.ex:7 (hop 2)",
            "MyAppWeb.CheckoutController.create/2 @my_app_web/controllers/checkout_controller.ex:6 (hop 2)",
            "MyApp.Workers.RenewalCron.perform/1 @my_app/workers/renewal_cron.ex:7 (hop 3)",
        ])
    );
}

#[test]
fn what_complete_calls() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "MyApp.Checkout.complete/1 |> reaches()"),
        sorted(&[
            "MyApp.Orders.invoice_for/1 @my_app/checkout.ex:5",
            "MyApp.Billing.charge/2 @my_app/checkout.ex:7",
            "MyApp.Orders.mark_complete/2 @my_app/checkout.ex:8",
        ])
    );
}

#[test]
fn what_the_renewal_job_calls_all_the_way_down() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "MyApp.Workers.RenewalCron.perform/1 |> reaches(depth: 3)"),
        sorted(&[
            "MyApp.Subscriptions.Scheduler.renew_due/1 @my_app/workers/renewal_cron.ex:7",
            "DateTime.utc_now/0 @my_app/workers/renewal_cron.ex:7",
            "MyApp.Repo.all/1 @my_app/subscriptions/scheduler.ex:6 (hop 2)",
            "MyApp.Subscriptions.Scheduler.due_query/1 @my_app/subscriptions/scheduler.ex:6 (hop 2)",
            "Enum.each/2 @my_app/subscriptions/scheduler.ex:7 (hop 2)",
            "MyApp.Subscriptions.Renewal.renew/1 @my_app/subscriptions/scheduler.ex:7 (hop 2)",
            "Ecto.Query.where/3 @my_app/subscriptions/scheduler.ex:10 (hop 3)",
            "MyApp.Subscriptions.Plan.next_invoice/1 @my_app/subscriptions/renewal.ex:7 (hop 3)",
            "MyApp.Billing.charge/2 @my_app/subscriptions/renewal.ex:8 (hop 3)",
        ])
    );
}

#[test]
fn what_is_built_on_a_module() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "Oban.Worker |> used_by()"),
        sorted(&["MyApp.Workers.RenewalCron (use)", "MyApp.Workers.RetryCharge (use)", "MyApp.Workers.SendReceipt (use)"])
    );
    assert_eq!(ask(&m, "MyApp.PaymentProvider |> used_by()"), sorted(&["MyApp.Gateway (@behaviour)"]));
}

#[test]
fn the_whole_project_narrowed() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "modules() |> within(MyApp.Workers)"),
        sorted(&["MyApp.Workers.RenewalCron", "MyApp.Workers.RetryCharge", "MyApp.Workers.SendReceipt"])
    );
    assert_eq!(ask(&m, "functions(named: \"mark_*\")"), sorted(&["MyApp.Billing.mark_paid/2", "MyApp.Orders.mark_complete/2"]));
}

#[test]
fn from_call_sites_up() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "MyApp.Repo |> called_by() |> modules()"),
        sorted(&[
            "MyApp.Billing x1",
            "MyApp.Orders x2",
            "MyApp.Subscriptions.Scheduler x1",
            "MyApp.Workers.RetryCharge x1",
            "MyAppWeb.InvoiceController x1",
        ])
    );
    assert_eq!(
        ask(&m, "MyApp.Repo |> called_by() |> functions()"),
        sorted(&[
            "MyApp.Billing.mark_paid/2",
            "MyApp.Orders.invoice_for/1",
            "MyApp.Orders.mark_complete/2",
            "MyApp.Subscriptions.Scheduler.renew_due/1",
            "MyApp.Workers.RetryCharge.perform/1",
            "MyAppWeb.InvoiceController.pay/2",
        ])
    );
}

#[test]
fn a_claim_breaks_and_then_holds_when_the_code_changes() {
    let q = "MyApp.Repo\n|> called_by()\n|> within(MyAppWeb)\n|> expect_none()";
    let (_d, m) = shop(false);
    let a = run(&m, q);
    assert_eq!(a.holds, Some(false));
    assert_eq!(a.items.iter().map(short).collect::<Vec<_>>(), vec!["MyAppWeb.InvoiceController.pay/2 @my_app_web/controllers/invoice_controller.ex:7"]);

    let (_d2, changed) = shop(true);
    assert_eq!(run(&changed, q).holds, Some(true));
    assert!(ask(&changed, "MyApp.Billing.charge/2 |> called_by()").contains(&"MyApp.Admin.Refunds.recharge/1 @my_app/admin/refunds.ex:6".to_string()));
}

#[test]
fn short_names_and_the_projects_own_modules_first() {
    let (_d, m) = shop(false);
    // `Repo` would also match `Ecto.Repo`; the project's own wins.
    assert_eq!(ask(&m, "Repo |> called_by() |> modules()").len(), 5);
    assert_eq!(ask(&m, "Billing.charge/2 |> called_by()").len(), 4);
}

#[test]
fn errors_say_what_went_wrong() {
    let (_d, m) = shop(false);
    assert_eq!(error(&m, "MyApp.Billing.charge/2 |> used_by()"), "`used_by()` takes a module — here it gets a function from `MyApp.Billing.charge/2`.");
    assert_eq!(error(&m, "MyApp.Billing.charge/2 |> callers()"), "No step `callers()` — did you mean `called_by()`?");
    assert_eq!(error(&m, "Biling.charge |> called_by()"), "No module `Biling` in this project, or called by it.");
    assert_eq!(
        error(&m, "MyApp.Billing.charge/2 |> called_by() |> named(\"x\")"),
        "`named` is an option now — `functions(named: \"handle_*\")`, `modules(named: \"*Controller\")`."
    );
    assert!(error(&m, "functions()").starts_with("`functions()` would list the whole project"));
    assert_eq!(error(&m, "MyApp.Billing |> functions(x)"), "`functions()` takes nothing, or `named: \"handle_*\"`.");
    assert_eq!(error(&m, "MyApp.Billing.charge/2 |> called_by(depth: x)"), "`called_by()` takes nothing, or `depth: 3` — how many hops to follow.");
    assert_eq!(error(&m, "MyApp.Billing.charge/2 |> "), "A `|>` with no step after it.");
    let e = run(&m, "MyApp.Billing.charge/2 |> callers()").error.unwrap();
    assert_eq!((e.start, e.end), (26, 35), "the error points at the step");
}

#[test]
fn the_origin_is_described_for_the_graph() {
    let (_d, m) = shop(false);
    let a = run(&m, "MyApp.Billing.charge/2 |> called_by()");
    let o = a.origin.unwrap();
    assert_eq!((o.module.as_str(), o.fun.as_deref(), o.arity, o.in_project, o.line), ("MyApp.Billing", Some("charge"), Some(2), true, Some(6)));
    assert_eq!(a.labels.get("MyApp.Billing").map(String::as_str), Some("Billing"));
}

#[test]
fn kinds_flow_statically() {
    let (_d, m) = shop(false);
    assert_eq!(kind_of(&m, "MyApp.Repo |> called_by() "), Some(Kind::Sites));
    assert_eq!(kind_of(&m, "Oban.Worker"), Some(Kind::Modref));
    assert_eq!(kind_of(&m, "functions(named: \"x\")"), Some(Kind::Functions));
    assert_eq!(kind_of(&m, "MyApp.Billing |> functions()"), Some(Kind::Functions));
    assert_eq!(kind_of(&m, "MyApp.Repo |> used_by()"), Some(Kind::Modules));
}

#[test]
fn completion_offers_what_fits() {
    let (_d, m) = shop(false);
    let labels = |t: &str| analyze(&m, t, t.encode_utf16().count()).options.iter().map(|o| o.label.clone()).collect::<Vec<_>>();
    // A function gets what a function can do; a module, what a module can.
    assert_eq!(labels("MyApp.Billing.charge/2 |> "), vec!["called_by()", "reaches()"]);
    assert_eq!(labels("Oban.Worker |> "), vec!["called_by()", "reaches()", "used_by()", "functions()"]);
    assert_eq!(labels("MyApp.Repo |> called_by() |> "), vec!["functions()", "modules()", "within(…)", "expect_none()"]);
    assert_eq!(labels("MyApp.Billing |> functions("), vec!["named: \"…\""]);
    assert_eq!(labels("Oban.Worker |> u"), vec!["used_by()"]);
    assert_eq!(labels("MyApp.Billing.ch"), vec!["Billing.charge/2"]);
    assert!(labels("Bill").contains(&"Billing".to_string()));
    assert!(labels("x |> called_by() |> within(Work").contains(&"MyApp.Workers".to_string()));
    let a = analyze(&m, "Bill", 4);
    assert_eq!(a.options[0].insert, "MyApp.Billing |> ");
    assert_eq!(a.start, 0);
}

#[test]
fn tokens_mark_unknown_names_and_steps() {
    let (_d, m) = shop(false);
    let t = complete::tokens(&m, "Biling.charge |> callerz() |> within(MyAppWeb)");
    let kinds: Vec<(&str, bool)> = t.iter().map(|t| (t.kind, t.bad)).collect();
    assert_eq!(kinds, vec![("ref", true), ("pipe", false), ("step", true), ("pipe", false), ("step", false), ("ref", false)]);
}

#[test]
fn every_query_counts_what_it_could_not_see() {
    let (_d, m) = shop(false);
    let a = run(&m, "MyApp.Billing.charge/2 |> called_by()");
    assert_eq!((a.unfollowed, a.partial, a.skipped), (0, 0, 0));
}

#[test]
fn a_modules_functions_public_and_private() {
    let (_d, m) = shop(false);
    let a = run(&m, "MyApp.Billing |> functions()");
    let v: Vec<String> = a.items.iter().map(|i| match i {
        Item::Fn(f) => format!("{}/{}{}", f.name, f.arity, if f.private { " (private)" } else { "" }),
        _ => unreachable!(),
    }).collect();
    assert_eq!(v, vec!["charge/2", "mark_paid/2", "explain/1", "to_cents/1 (private)"]);
    assert_eq!(ask(&m, "MyApp.Billing |> functions(named: \"mark_*\")"), sorted(&["MyApp.Billing.mark_paid/2"]));
    assert_eq!(error(&m, "Oban.Worker |> functions()"), "`Oban.Worker` is not in this project, so its functions cannot be read.");
}

#[test]
fn modules_and_functions_by_name_anywhere() {
    let (_d, m) = shop(false);
    assert_eq!(ask(&m, "modules(named: \"*Controller\")"), sorted(&["MyAppWeb.CheckoutController", "MyAppWeb.InvoiceController"]));
    assert_eq!(ask(&m, "MyApp.Repo |> called_by() |> modules(named: \"R*\")"), sorted(&["MyApp.Workers.RetryCharge x1"]));
}

#[test]
fn calls_is_gone_and_says_what_replaced_it() {
    let (_d, m) = shop(false);
    assert_eq!(error(&m, "MyApp.Checkout.complete/1 |> calls()"), "No step `calls()` — did you mean `reaches()`?");
}
