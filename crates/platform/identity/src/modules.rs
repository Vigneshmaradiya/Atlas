//! The business modules an organisation can switch on and off (ADR 0016). The list lives in code so the API and the
//! web app agree on the ids; which modules a tenant has switched off lives in `tenant_modules`.

pub struct Module {
    pub id: &'static str,
    pub label: &'static str,
    /// Core modules are always on: switching off administration would leave no way to switch anything back on.
    pub core: bool,
    /// Modules that must be on for this one to work.
    pub requires: &'static [&'static str],
    /// Permission prefixes (`purchase_order` for `purchase_order.read`) this module owns. Switching it off removes them.
    pub prefixes: &'static [&'static str],
}

pub const MODULES: &[Module] = &[
    Module {
        id: "administration",
        label: "Administration",
        core: true,
        requires: &[],
        prefixes: &[],
    },
    Module {
        id: "master-data",
        label: "Master data",
        core: true,
        requires: &[],
        prefixes: &[],
    },
    Module {
        id: "reports",
        label: "Reports",
        core: true,
        requires: &[],
        prefixes: &[],
    },
    Module {
        id: "inventory",
        label: "Inventory",
        core: false,
        requires: &[],
        prefixes: &["stock", "reorder_level"],
    },
    Module {
        id: "procurement",
        label: "Procurement",
        core: false,
        requires: &["inventory"],
        prefixes: &[
            "purchase_order",
            "supplier",
            "goods_receipt",
            "approval_policy",
            "requisition",
        ],
    },
    Module {
        id: "finance",
        label: "Finance",
        core: false,
        requires: &[],
        prefixes: &["finance", "account", "journal", "period"],
    },
    Module {
        id: "sales",
        label: "Sales",
        core: false,
        requires: &["inventory"],
        prefixes: &["customer", "quotation", "sales_order", "delivery"],
    },
    Module {
        id: "controlling",
        label: "Controlling",
        core: false,
        requires: &["finance"],
        prefixes: &["cost_centre", "budget"],
    },
    Module {
        id: "manufacturing",
        label: "Manufacturing",
        core: false,
        requires: &["inventory"],
        prefixes: &["bom", "production_order"],
    },
];

pub fn module(id: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.id == id)
}

/// True when `permission` belongs to a module in `off`.
pub fn is_switched_off(permission: &str, off: &[String]) -> bool {
    let prefix = permission.split('.').next().unwrap_or_default();
    MODULES
        .iter()
        .any(|m| off.iter().any(|o| o == m.id) && m.prefixes.contains(&prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_off_removes_only_that_modules_permissions() {
        let off = vec!["procurement".to_string()];
        assert!(is_switched_off("purchase_order.read", &off));
        assert!(is_switched_off("goods_receipt.write", &off));
        assert!(!is_switched_off("stock.read", &off));
        assert!(!is_switched_off("warehouse.read", &off));
    }

    #[test]
    fn dependencies_name_real_switchable_modules() {
        for m in MODULES {
            for r in m.requires {
                assert!(module(r).is_some_and(|d| !d.core), "{} requires {r}", m.id);
            }
            assert!(!m.core || m.prefixes.is_empty());
        }
    }

    #[test]
    fn sales_permissions_belong_to_sales() {
        let off = vec!["sales".to_string()];
        for p in [
            "customer.read",
            "quotation.write",
            "sales_order.confirm",
            "delivery.reverse",
        ] {
            assert!(is_switched_off(p, &off), "{p}");
            assert!(!is_switched_off(p, &["procurement".to_string()]), "{p}");
        }
    }

    #[test]
    fn requisitions_belong_to_procurement() {
        let off = vec!["procurement".to_string()];
        for p in [
            "requisition.read",
            "requisition.write",
            "requisition.approve",
        ] {
            assert!(is_switched_off(p, &off), "{p}");
            assert!(!is_switched_off(p, &["inventory".to_string()]), "{p}");
        }
    }
}
