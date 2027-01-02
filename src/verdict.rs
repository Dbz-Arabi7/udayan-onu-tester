#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Passed,
    Failed,
    Pending,
    NotRun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Ready,
    Reject,
    Incomplete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerdictResult {
    pub verdict: Verdict,
    pub reason: String,
}

pub fn evaluate(
    link: CheckState,
    pon_registration: CheckState,
    optical_in_range: CheckState,
    reachable_identity: CheckState,
    confirmed_failure_after_reference_retest: bool,
) -> VerdictResult {
    if confirmed_failure_after_reference_retest {
        return VerdictResult {
            verdict: Verdict::Reject,
            reason: "A failure persisted after retesting with a known-good reference cable."
                .to_owned(),
        };
    }
    if link == CheckState::Passed
        && pon_registration == CheckState::Passed
        && optical_in_range == CheckState::Passed
        && reachable_identity == CheckState::Passed
    {
        return VerdictResult {
            verdict: Verdict::Ready,
            reason:
                "Ethernet link, ONU identity, PON registration and optical power checks all passed."
                    .to_owned(),
        };
    }
    let mut missing = Vec::new();
    for (name, state) in [
        ("Ethernet link", link),
        ("confirmed ONU identity", reachable_identity),
        ("PON registration", pon_registration),
        ("optical power", optical_in_range),
    ] {
        match state {
            CheckState::Passed => {}
            CheckState::Failed => missing.push(format!(
                "{name} failed but has not been confirmed with a known-good reference cable"
            )),
            CheckState::Pending => missing.push(format!("{name} is pending")),
            CheckState::NotRun => missing.push(format!("{name} was not run")),
        }
    }
    VerdictResult {
        verdict: Verdict::Incomplete,
        reason: missing.join("; ") + ".",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn eval(
        link: CheckState,
        pon: CheckState,
        optical: CheckState,
        identity: CheckState,
        retest: bool,
    ) -> Verdict {
        evaluate(link, pon, optical, identity, retest).verdict
    }
    #[test]
    fn ready_requires_every_required_check() {
        assert_eq!(
            eval(
                CheckState::Passed,
                CheckState::Passed,
                CheckState::Passed,
                CheckState::Passed,
                false
            ),
            Verdict::Ready
        );
        assert_eq!(
            eval(
                CheckState::Passed,
                CheckState::Pending,
                CheckState::Passed,
                CheckState::Passed,
                false
            ),
            Verdict::Incomplete
        );
        assert_eq!(
            eval(
                CheckState::Passed,
                CheckState::Passed,
                CheckState::NotRun,
                CheckState::Passed,
                false
            ),
            Verdict::Incomplete
        );
        assert_eq!(
            eval(
                CheckState::Passed,
                CheckState::Passed,
                CheckState::Passed,
                CheckState::NotRun,
                false
            ),
            Verdict::Incomplete
        );
    }
    #[test]
    fn first_failure_or_missing_ip_is_not_reject() {
        assert_eq!(
            eval(
                CheckState::Failed,
                CheckState::Pending,
                CheckState::Pending,
                CheckState::NotRun,
                false
            ),
            Verdict::Incomplete
        );
        assert_eq!(
            eval(
                CheckState::Passed,
                CheckState::Passed,
                CheckState::Passed,
                CheckState::Failed,
                false
            ),
            Verdict::Incomplete
        );
    }
    #[test]
    fn confirmed_reference_retest_failure_rejects() {
        assert_eq!(
            eval(
                CheckState::Failed,
                CheckState::Pending,
                CheckState::Pending,
                CheckState::NotRun,
                true
            ),
            Verdict::Reject
        );
    }
    #[test]
    fn reason_names_the_missing_checks() {
        let result = evaluate(
            CheckState::Passed,
            CheckState::Pending,
            CheckState::NotRun,
            CheckState::Failed,
            false,
        );
        assert!(result.reason.contains("PON registration is pending"));
        assert!(result.reason.contains("optical power was not run"));
        assert!(result.reason.contains("confirmed ONU identity failed"));
    }
}
