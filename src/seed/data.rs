//! Mock hub records. Pairs with the local ADRs the Mac app seeds, so Sync hits each conflict kind.

use mongodb::bson::{self, oid::ObjectId};

use crate::{
    adrs::{AdrDoc, Status},
    specs::SpecDoc,
};

/// Recorded as the author of every mock record, so none is attributed to the signed-in user.
pub const SEED_AUTHOR: &str = "seed@example.com";

const SPEC_PAYMENT_RETRIES: &str = "3fa9c2d1_Spec_001_payment-retries";
const SPEC_REFUNDS: &str = "3fa9c2d1_Spec_002_refund-policy";
const SPEC_MONTHLY_REPORTS: &str = "3fa9c2d1_Spec_003_monthly-reports";

/// A Concept name with its Aliases.
pub struct MockConcept {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
}

pub const CONCEPTS: [MockConcept; 6] = [
    MockConcept {
        name: "Payment Retry",
        aliases: &["Retry"],
    },
    MockConcept {
        name: "Exponential Backoff",
        aliases: &["Backoff"],
    },
    MockConcept {
        name: "Refund",
        aliases: &[],
    },
    MockConcept {
        name: "Idempotency Key",
        aliases: &[],
    },
    MockConcept {
        name: "Monthly Report",
        aliases: &[],
    },
    MockConcept {
        name: "Ledger",
        aliases: &[],
    },
];

pub fn specs(project_id: ObjectId, now: bson::DateTime) -> Vec<SpecDoc> {
    let spec = |spec_id: &str, title: &str, content: &str| SpecDoc {
        project_id,
        spec_id: spec_id.to_owned(),
        title: title.to_owned(),
        content: content.to_owned(),
        created_by: SEED_AUTHOR.to_owned(),
        created_at: now,
        updated_at: now,
    };
    vec![
        spec(
            SPEC_PAYMENT_RETRIES,
            "Payment retries",
            "# Payment retries\n\nA failed charge is retried a bounded number of times before it is reported as failed.",
        ),
        spec(
            SPEC_REFUNDS,
            "Refund policy",
            "# Refund policy\n\nA refund is issued once per charge and recorded in the ledger.",
        ),
        spec(
            SPEC_MONTHLY_REPORTS,
            "Monthly reports",
            "# Monthly reports\n\nRevenue and refunds are summarized per calendar month.",
        ),
    ]
}

pub fn adrs(project_id: ObjectId, now: bson::DateTime) -> Vec<AdrDoc> {
    let adr = |adr_id: &str, title: &str, decisions_taken: &str| AdrDoc {
        project_id,
        adr_id: adr_id.to_owned(),
        status: Status::Accepted,
        title: title.to_owned(),
        problem_statement: "Describes why this decision was needed.".to_owned(),
        decisions_taken: decisions_taken.to_owned(),
        alternate_decisions: "None considered.".to_owned(),
        consequences: "Follow the decision in the affected code.".to_owned(),
        affects: Vec::new(),
        concepts: Vec::new(),
        rules: Vec::new(),
        rule_checks: Vec::new(),
        spec: None,
        supersedes: Vec::new(),
        superseded_by: None,
        created_by: SEED_AUTHOR.to_owned(),
        updated_by: SEED_AUTHOR.to_owned(),
        created_at: now,
        updated_at: now,
    };
    let strings = |items: &[&str]| items.iter().map(|item| (*item).to_owned()).collect();

    vec![
        AdrDoc {
            affects: strings(&["src/notifications/"]),
            concepts: strings(&["Payment Retry"]),
            spec: Some(SPEC_PAYMENT_RETRIES.to_owned()),
            ..adr(
                "Sam_ADR_001",
                "Retry failed payments",
                "Retry a failed charge up to three times, waiting longer after each attempt.",
            )
        },
        AdrDoc {
            affects: strings(&["src/refunds/"]),
            concepts: strings(&["Refund", "Ledger"]),
            spec: Some(SPEC_REFUNDS.to_owned()),
            ..adr(
                "Sam_ADR_002",
                "Issue refunds once",
                "Refund a charge at most once and record the refund in the ledger.",
            )
        },
        AdrDoc {
            affects: strings(&["src/payments/"]),
            concepts: strings(&["Payment Retry", "Exponential Backoff", "Idempotency Key"]),
            rules: strings(&["retries use exponential backoff"]),
            spec: Some(SPEC_PAYMENT_RETRIES.to_owned()),
            ..adr(
                "Sam_ADR_003",
                "Back off between retries",
                "Space payment retries with exponential backoff and reuse the idempotency key.",
            )
        },
        AdrDoc {
            affects: strings(&["src/reports/"]),
            concepts: strings(&["Monthly Report"]),
            spec: Some(SPEC_MONTHLY_REPORTS.to_owned()),
            ..adr(
                "Sam_ADR_004",
                "Generate monthly reports",
                "Build the revenue report once per calendar month from the ledger.",
            )
        },
    ]
}
