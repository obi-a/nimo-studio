use nimo_core::{Error, Result, money::Usd};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Operation {
    pub id: String,
    pub kind: String,
    pub estimated_max: Usd,
    pub reserved: Usd,
    pub state: String,
    pub provider_reported_actual: Option<Usd>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ledger {
    pub budget_usd: Usd,
    pub operations: Vec<Operation>,
    pub overrun: bool,
}
impl Ledger {
    pub fn new(cap: Usd) -> Result<Self> {
        if cap.0 == 0 {
            return Err(Error::new(
                6,
                "BUDGET_REQUIRED",
                "A positive explicit USD cap is required",
            ));
        }
        Ok(Self {
            budget_usd: cap,
            operations: vec![],
            overrun: false,
        })
    }
    pub fn committed(&self) -> Result<Usd> {
        self.operations.iter().try_fold(Usd(0), |total, op| {
            total.plus(op.provider_reported_actual.unwrap_or(op.reserved))
        })
    }
    pub fn reserve(&mut self, kind: &str, maximum: Usd) -> Result<String> {
        if self.overrun || self.committed()?.plus(maximum)? > self.budget_usd {
            return Err(Error::new(
                6,
                "BUDGET_EXHAUSTED",
                "Known spend plus active and uncertain reservations exceeds the run cap",
            ));
        }
        let id = format!("op-{}", uuid::Uuid::new_v4());
        self.operations.push(Operation {
            id: id.clone(),
            kind: kind.into(),
            estimated_max: maximum,
            reserved: maximum,
            state: "reserved".into(),
            provider_reported_actual: None,
        });
        Ok(id)
    }
    pub fn state(&mut self, id: &str, state: &str) -> Result<()> {
        let op = self
            .operations
            .iter_mut()
            .find(|op| op.id == id)
            .ok_or_else(|| {
                Error::new(10, "LEDGER_OPERATION_MISSING", "Operation not registered")
            })?;
        op.state = state.into();
        Ok(())
    }
    pub fn reconcile(&mut self, id: &str, actual: Option<Usd>) -> Result<()> {
        let op = self
            .operations
            .iter_mut()
            .find(|op| op.id == id)
            .ok_or_else(|| {
                Error::new(10, "LEDGER_OPERATION_MISSING", "Operation not registered")
            })?;
        if let Some(actual) = actual {
            op.provider_reported_actual = Some(actual);
            op.state = "reconciled".into();
            if actual > op.reserved {
                self.overrun = true;
                return Err(Error::new(
                    6,
                    "PROVIDER_COST_OVERRUN",
                    "Provider reported more than the reserved maximum; all further paid work stopped",
                ));
            }
        } else {
            op.state = "unknown".into();
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reservations_unknown_costs_and_overruns() {
        let mut l = Ledger::new(Usd(100)).unwrap();
        let op = l.reserve("video", Usd(70)).unwrap();
        assert!(l.reserve("video", Usd(40)).is_err());
        l.reconcile(&op, None).unwrap();
        assert!(l.reserve("voice", Usd(40)).is_err());
        l.reconcile(&op, Some(Usd(20))).unwrap();
        assert!(l.reserve("video", Usd(70)).is_ok());
    }
    #[test]
    fn overrun_halts_even_when_total_cap_has_room() {
        let mut l = Ledger::new(Usd(100)).unwrap();
        let op = l.reserve("video", Usd(10)).unwrap();
        assert!(l.reconcile(&op, Some(Usd(11))).is_err());
        assert!(l.reserve("text", Usd(1)).is_err());
    }
}
