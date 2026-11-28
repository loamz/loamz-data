//! What people do with a workspace's data beyond the engines: alerts on a query, and the Superset door (dashboards and SQL Lab).

pub mod alerts;
pub mod superset;

pub use alerts::model::NotifyConfig;
pub use alerts::notify;
pub use alerts::service::send_alert;
