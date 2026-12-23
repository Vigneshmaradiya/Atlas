#![allow(dead_code)] // each test binary uses a different subset of these helpers
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_procurement::*;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

pub struct W {
    pub tenant: Uuid,
    pub company: Uuid,
    pub user: Uuid,
    pub approver: Uuid,
    pub supplier: Uuid,
    pub warehouse: Uuid,
    pub p1: Uuid,
    pub p2: Uuid,
}

pub fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

/// A tenant with a user, company, warehouse, supplier, a unit and two products (committed).
pub async fn world(pool: &PgPool, name: &str) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(tenant)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap();
    let approver: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(tenant)
    .bind(format!("{name}-approver"))
    .fetch_one(pool)
    .await
    .unwrap();
    let actor = Actor {
        user_id: user,
        request_id: "setup",
    };
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &actor,
        atlas_organisation::NewCompany { name: "Co".into() },
    )
    .await
    .unwrap();
    let wh = atlas_organisation::create_warehouse(
        &mut tx,
        &actor,
        atlas_organisation::NewWarehouse {
            company_id: co.id,
            code: "MAIN".into(),
            name: "Main".into(),
        },
    )
    .await
    .unwrap();
    let sup = atlas_master_data::create_supplier(
        &mut tx,
        &actor,
        atlas_master_data::NewSupplier {
            extensions: None,
            code: "S1".into(),
            name: "Supplier".into(),
            email: None,
            phone: None,
        },
    )
    .await
    .unwrap();
    let unit = atlas_master_data::create_unit(
        &mut tx,
        &actor,
        atlas_master_data::NewUnit {
            code: "KG".into(),
            name: "Kg".into(),
        },
    )
    .await
    .unwrap();
    let mk = |sku: &str| atlas_master_data::NewProduct {
        extensions: None,
        sku: sku.into(),
        name: sku.into(),
        unit_id: unit.id,
    };
    let p1 = atlas_master_data::create_product(&mut tx, &actor, mk("P1"))
        .await
        .unwrap();
    let p2 = atlas_master_data::create_product(&mut tx, &actor, mk("P2"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        company: co.id,
        user,
        approver,
        supplier: sup.id,
        warehouse: wh.id,
        p1: p1.id,
        p2: p2.id,
    }
}

pub fn line(product: Uuid, qty: &str, price: &str) -> NewLine {
    NewLine {
        product_id: product,
        quantity: d(qty),
        unit_price: d(price),
        tax_rate: None,
        tax_code_id: None,
        tax_group_id: None,
        unit_id: None,
        extensions: None,
    }
}

pub fn input(w: &W, lines: Vec<NewLine>) -> PurchaseOrderInput {
    PurchaseOrderInput {
        order_date: None,
        exchange_rate: None,
        supplier_id: w.supplier,
        warehouse_id: w.warehouse,
        currency: None,
        expected_date: None,
        notes: None,
        extensions: None,
        lines,
    }
}

pub fn approver(w: &W) -> Actor<'static> {
    Actor {
        user_id: w.approver,
        request_id: "t",
    }
}

pub fn actor(w: &W) -> Actor<'static> {
    Actor {
        user_id: w.user,
        request_id: "t",
    }
}

/// A second company in the same tenant, with its own warehouse. Returns (company id, warehouse id).
pub async fn second_company(pool: &PgPool, w: &W, name: &str) -> (Uuid, Uuid) {
    let actor = Actor {
        user_id: w.user,
        request_id: "setup",
    };
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &actor,
        atlas_organisation::NewCompany { name: name.into() },
    )
    .await
    .unwrap();
    let wh = atlas_organisation::create_warehouse(
        &mut tx,
        &actor,
        atlas_organisation::NewWarehouse {
            company_id: co.id,
            code: "MAIN2".into(),
            name: "Main".into(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (co.id, wh.id)
}
