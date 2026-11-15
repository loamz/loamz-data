//! What people keep in a workspace to come back to: saved queries. Above compute in the service line: a saved query is run through it.

pub mod alerts;
pub mod queries;
pub mod superset;

pub use alerts::model::NotifyConfig;
pub use alerts::notify;
pub use alerts::service::send_alert;
