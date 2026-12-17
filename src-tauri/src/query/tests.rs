//! The answers, pinned — `IMPLEMENTATION_PLAN.md` §12's table, against
//! `tests/fixtures/shop` (the dummy project `mockup/ask.html` answers from).
//! If an answer here drifts from the mockup, this fails first.

use super::complete::analyze;
use super::*;
use crate::model::tests::{shop, shop_with};

fn short(i: &Item) -> String {
    match i {
        Item::Site(s) => {
            let who = if s.out {
                format!("{}.{}/{}", s.target.module, s.target.fun, s.target.arity)
            } else if let Some(c) = &s.caller {
                format!("{}.{}/{}", s.module, c.name, c.arity)
            } else {
                format!("{} [{}]", s.module, s.at.as_deref().expect("a caller, or the macro it is in"))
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
        Item::Test(t) => format!(
            "{} {}{} @{}:{}{}",
            t.module,
            t.describe.as_ref().map(|d| format!("› {d} › ")).unwrap_or_default(),
            t.name,
            t.rel.rsplit('/').next().unwrap_or(""),
            t.line,
            t.via.as_ref().map(|v| format!(" via {v}")).unwrap_or_default()
        ),
        Item::Cycle(c) => c.modules.join(" → "),
        Item::Step(st) => format!("{} {}.{}/{}", st.verdict, st.module, st.name, st.arity),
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
    assert_eq!(labels("MyApp.Billing.charge/2 |> "), vec!["called_by()", "reaches()", "unit_tests()", "untested()", "only_called_inside()", "largest()", "signals()"]);
    assert_eq!(labels("MyApp.Billing.charge/2 |> u"), vec!["unit_tests()", "untested()"]);
    // A module gets what a module can do — including what its functions can.
    let module_steps = labels("Oban.Worker |> ");
    for s in ["called_by()", "reaches()", "used_by()", "functions()", "modules()", "untested()", "largest()", "cycles()"] {
        assert!(module_steps.contains(&s.to_string()), "{s} missing from {module_steps:?}");
    }
    assert!(!module_steps.contains(&"within(…)".to_string()));
    assert_eq!(labels("MyApp.Repo |> called_by() |> "), vec!["functions()", "modules()", "within(…)", "outside(…)", "expect_none()"]);
    assert_eq!(labels("MyApp.Billing |> functions("), vec!["named: \"…\""]);
    assert_eq!(labels("Oban.Worker |> u"), vec!["used_by()", "unit_tests()", "untested()"]);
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

// ---- stage one ---------------------------------------------------------------

#[test]
fn the_tests_that_call_it() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "MyApp.Billing.charge/2 |> unit_tests()"),
        sorted(&[
            "MyApp.BillingTest › charge/2 › captures and marks the invoice paid @billing_test.exs:11",
            "MyApp.BillingTest › charge/2 › a declined card returns its reason @billing_test.exs:15",
        ])
    );
    let a = run(&m, "MyApp.Billing.charge/2 |> unit_tests(depth: 2)");
    assert_eq!(a.depth, 2);
    assert!(ask(&m, "MyApp.Billing.charge/2 |> unit_tests(depth: 2)")
        .contains(&"MyApp.CheckoutTest completes an order @checkout_test.exs:5 via MyApp.Checkout.complete/1".to_string()));
    // A module: the tests that call any of its functions.
    assert_eq!(ask(&m, "MyApp.Checkout |> unit_tests()"), sorted(&["MyApp.CheckoutTest completes an order @checkout_test.exs:5"]));
}

#[test]
fn what_no_test_calls_from_a_module_a_namespace_or_one_function() {
    let (_d, m) = shop(false);
    let a = run(&m, "MyApp.Billing |> untested()");
    assert_eq!(a.total, Some(3));
    assert_eq!(ask(&m, "MyApp.Billing |> untested()"), sorted(&["MyApp.Billing.explain/1", "MyApp.Billing.mark_paid/2"]));
    assert!(ask(&m, "MyApp.Billing.charge/2 |> untested()").is_empty());
    // A namespace is every function under it; the tested ones drop out.
    let all = ask(&m, "MyApp |> untested()");
    assert!(all.contains(&"MyApp.Gateway.capture/2".to_string()) && !all.contains(&"MyApp.Billing.charge/2".to_string()));
}

#[test]
fn public_but_only_used_at_home() {
    let (_d, m) = shop(false);
    let a = run(&m, "MyApp.Billing |> only_called_inside()");
    let v: Vec<String> = a.items.iter().map(|i| match i {
        Item::Fn(f) => format!("{}/{} {}", f.name, f.arity, f.detail.clone().unwrap_or_default()),
        _ => unreachable!(),
    }).collect();
    assert_eq!(v, vec!["mark_paid/2 called by charge/2", "explain/1 called by charge/2"]);
}

#[test]
fn the_biggest_functions_anywhere_or_in_one_module() {
    let (_d, m) = shop(false);
    let a = run(&m, "MyApp.Billing |> largest(2)");
    let v: Vec<String> = a.items.iter().map(|i| match i {
        Item::Fn(f) => format!("{}/{} {}", f.name, f.arity, f.size),
        _ => unreachable!(),
    }).collect();
    assert_eq!(v, vec!["charge/2 8", "mark_paid/2 5"]);
    assert_eq!(run(&m, "MyApp |> largest()").items.len(), 5);
    assert_eq!(error(&m, "MyApp |> largest(x)"), "`largest()` takes how many — `largest(5)`.");
}

#[test]
fn a_namespace_and_everything_under_a_module() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "MyApp.Subscriptions |> modules()"),
        sorted(&["MyApp.Subscriptions.Plan", "MyApp.Subscriptions.Renewal", "MyApp.Subscriptions.Scheduler"])
    );
    assert_eq!(ask(&m, "MyApp.Billing |> modules()"), sorted(&["MyApp.Billing", "MyApp.Billing.Invoice"]));
    assert_eq!(kind_of(&m, "MyApp.Subscriptions"), Some(Kind::Modules));
}

#[test]
fn a_module_in_is_a_module_level_answer_and_modules_follow_the_far_end() {
    let (_d, m) = shop(false);
    assert_eq!(run(&m, "MyApp.Billing |> called_by()").level, Some("module"));
    assert_eq!(run(&m, "MyApp.Billing.charge/2 |> called_by()").level, None);
    assert_eq!(run(&m, "MyApp.Billing |> called_by() |> modules()").level, None);
    // reaches() |> modules() is what it depends on — the called, not itself.
    assert_eq!(ask(&m, "MyApp.Billing |> reaches() |> modules()"), sorted(&["MyApp.Billing.Invoice x1", "MyApp.Gateway x1", "MyApp.Repo x1"]));
    assert_eq!(
        ask(&m, "MyApp.Billing |> called_by() |> modules()"),
        sorted(&["MyApp.Checkout x1", "MyApp.Subscriptions.Renewal x1", "MyApp.Workers.RetryCharge x1", "MyAppWeb.InvoiceController x1"])
    );
}

#[test]
fn what_crosses_a_boundary() {
    let (_d, m) = shop(false);
    assert_eq!(
        ask(&m, "MyApp.Subscriptions |> reaches() |> outside(MyApp.Subscriptions)"),
        sorted(&[
            "Ecto.Query.where/3 @my_app/subscriptions/scheduler.ex:10",
            "Enum.each/2 @my_app/subscriptions/scheduler.ex:7",
            "MyApp.Billing.charge/2 @my_app/subscriptions/renewal.ex:8",
            "MyApp.Repo.all/1 @my_app/subscriptions/scheduler.ex:6",
        ])
    );
    assert_eq!(
        ask(&m, "MyApp.Subscriptions |> called_by() |> outside(MyApp.Subscriptions)"),
        sorted(&["MyApp.Workers.RenewalCron.perform/1 @my_app/workers/renewal_cron.ex:7"])
    );
    // within() looks at the far end too: the claim reads as it should.
    assert_eq!(run(&m, "MyAppWeb |> reaches() |> within(MyApp.Repo) |> expect_none()").holds, Some(false));
}

#[test]
fn modules_that_call_each_other_in_a_loop() {
    let (_d, m) = shop(false);
    assert!(ask(&m, "MyApp |> cycles()").is_empty());
    assert_eq!(run(&m, "MyApp |> cycles() |> expect_none()").holds, Some(true));
    let (_d2, looped) = shop_with(&["shop_cycle"]);
    assert_eq!(ask(&looped, "MyApp |> cycles()"), vec!["MyApp.Billing → MyApp.Gateway"]);
    let a = run(&looped, "MyApp |> cycles()");
    let Item::Cycle(c) = &a.items[0] else { unreachable!() };
    assert_eq!(c.calls.iter().map(|s| format!("{}.{}", s.target.module, s.target.fun)).collect::<Vec<_>>(), vec!["MyApp.Gateway.capture", "MyApp.Billing.explain"]);
    // Every call making a link, each with the line to open.
    assert!(c.calls.iter().all(|s| s.line > 0 && s.caller.is_some()));
}

#[test]
fn implementers_and_their_callbacks() {
    let (_d, m) = shop_with(&["shop_behaviour"]);
    let a = run(&m, "MyApp.PaymentProvider |> used_by()");
    let v: Vec<String> = a.items.iter().map(|i| match i {
        Item::Module(x) => format!(
            "{} {}",
            x.module,
            x.callbacks.as_ref().unwrap().iter().map(|c| format!("{}/{}{}", c.name, c.arity, if c.line.is_some() { "✓" } else { "✗" })).collect::<Vec<_>>().join(" ")
        ),
        _ => unreachable!(),
    }).collect();
    // The incomplete one first.
    assert_eq!(v, vec!["MyApp.Gateway capture/2✓ refund/2✗", "MyApp.FakeGateway capture/2✓ refund/2✓"]);
    // An external behaviour has no known callbacks: the plain list.
    let (_d2, plain) = shop(false);
    let Item::Module(x) = &run(&plain, "Oban.Worker |> used_by()").items[0] else { unreachable!() };
    assert!(x.callbacks.is_none());
}

#[test]
fn what_a_flow_records_and_where_it_is_blind() {
    let (_d, m) = shop_with(&["shop_signals"]);
    let a = run(&m, "MyApp.Workers.RenewalCron.perform/1 |> signals(depth: 4)");
    assert_eq!(a.status, "ok", "{:?}", a.error);
    let steps: Vec<String> = a.items.iter().map(|i| match i {
        Item::Step(s) => format!(
            "{} {}.{}/{} [{}]{}",
            s.verdict,
            s.module.rsplit('.').next().unwrap(),
            s.name,
            s.arity,
            s.signals.iter().map(|x| format!("{}{} {}", x.kind, x.level.as_ref().map(|l| format!("·{l}")).unwrap_or_default(), x.text)).collect::<Vec<_>>().join("; "),
            if s.outside.is_empty() { String::new() } else { format!(" outside: {}", s.outside.join(", ")) }
        ),
        _ => unreachable!(),
    }).collect();
    assert_eq!(
        steps,
        vec![
            "visible RenewalCron.perform/1 [trace \"subscriptions.renew\"]",
            // A helper that only records is the caller's signal, not a step;
            // MapSet is the standard library, not outside the app.
            "visible Scheduler.renew_due/1 [log·info \"renewing #{length(subscriptions)} subscriptions\"; metric Metrics.renewals] outside: MyApp.Repo.all",
            "blind Scheduler.due_query/1 [] outside: Ecto.Query.where",
            "quiet Renewal.renew/1 []",
            "quiet Plan.next_invoice/1 []",
            // explain/1 only logs, so its log is charge's — by its message.
            "visible Billing.charge/2 [metric [:my_app, :billing, :charge]; log·error \"charge failed: #{inspect(reason)}\"]",
            "quiet Billing.to_cents/1 []",
            // decode/1 is a fifth hop: past depth 4.
            "blind Gateway.capture/2 [] outside: Req.post",
            "blind Billing.mark_paid/2 [] outside: MyApp.Repo.update",
        ]
    );
}

// ---- modules named in macros ----

#[test]
fn a_module_named_in_a_macro_is_called_from_there() {
    let (_d, m) = shop_with(&["shop_ash"]);
    assert_eq!(
        ask(&m, "MyApp.Ledger.Settle |> called_by()"),
        sorted(&["MyApp.Ledger.Journal [actions › create :post › change] @my_app/ledger/journal.ex:7"])
    );
    // A call written in a macro's anonymous function is a call, from the macro.
    assert!(ask(&m, "MyApp.Billing.charge/2 |> called_by()")
        .contains(&"MyApp.Ledger.Journal [actions › create :post › change] @my_app/ledger/journal.ex:8".to_string()));
    assert_eq!(
        ask(&m, "MyApp.Ledger.Journal |> reaches()"),
        sorted(&[
            "MyApp.Billing.charge/2 @my_app/ledger/journal.ex:8",
            "MyApp.Ledger./0 @my_app/ledger/journal.ex:2",
            "MyApp.Ledger.Settle./0 @my_app/ledger/journal.ex:7",
            "MyApp.Orders./0 @my_app/ledger/journal.ex:13",
        ])
    );
    // `belongs_to` one way is the data's shape, not a loop of calls.
    assert!(ask(&m, "MyApp |> cycles()").is_empty());
}
