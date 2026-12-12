//! Control and helper lifetime belong to an execution host's device, even when
//! several conversations have it open.
use super::{DeviceRef, driver::Driver};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};
use tokio::sync::{Mutex as AsyncMutex, watch};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct DeviceAccess {
    state: Mutex<Control>,
    pub(super) operations: AsyncMutex<()>,
    changed: watch::Sender<u64>,
}

#[derive(Default)]
struct Control {
    viewers: BTreeSet<Uuid>,
    owner: Option<Owner>,
    revision: u64,
}

#[derive(Clone, PartialEq, Eq)]
struct Owner {
    session: Uuid,
    client: Option<String>,
}

impl DeviceAccess {
    fn state(&self) -> MutexGuard<'_, Control> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) async fn cleanup_if_unused(&self, driver: &Driver, device: &DeviceRef) {
        let _operations = self.operations.lock().await;
        if self.state().viewers.is_empty() {
            driver.streams.reset(device).await;
            driver.ios.close(driver, &device.id).await;
        }
    }

    pub(super) fn owner(&self) -> Option<Uuid> {
        self.state().owner.as_ref().map(|owner| owner.session)
    }

    fn notify(&self) {
        self.changed
            .send_modify(|epoch| *epoch = epoch.wrapping_add(1));
    }

    pub(super) fn set_manual(
        &self,
        session: Uuid,
        enabled: bool,
        client: Option<String>,
    ) -> Result<(), String> {
        let mut state = self.state();
        if !state.viewers.contains(&session) {
            return Err("The active simulator changed.".into());
        }
        let next = if enabled {
            if state
                .owner
                .as_ref()
                .is_some_and(|owner| owner.session != session)
            {
                return Err("Another conversation is controlling this simulator.".into());
            }
            Some(Owner { session, client })
        } else {
            // An explicit return can release the conversation's control. A view's
            // cleanup can only release the control it acquired.
            if !state.owner.as_ref().is_some_and(|owner| {
                owner.session == session && (client.is_none() || owner.client == client)
            }) {
                return Ok(());
            }
            None
        };
        if state.owner != next {
            state.owner = next;
            state.revision = state.revision.wrapping_add(1);
            self.notify();
        }
        Ok(())
    }

    pub(super) fn authorize(
        &self,
        session: Uuid,
        agent: bool,
        needs_takeover: bool,
    ) -> Result<watch::Receiver<u64>, String> {
        let state = self.state();
        match &state.owner {
            Some(_) if agent => Err("The user is controlling this device.".into()),
            Some(owner) if owner.session != session => {
                Err("Another conversation is controlling this simulator.".into())
            }
            None if needs_takeover => {
                Err("Take control in the Device panel before sending input.".into())
            }
            _ => Ok(self.changed.subscribe()),
        }
    }

    /// Notified whenever the user takes or returns control.
    pub(super) fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    pub(super) fn revision(&self) -> u64 {
        self.state().revision
    }

    pub(super) fn invalidate_snapshot(&self) {
        let mut state = self.state();
        state.revision = state.revision.wrapping_add(1);
    }
}

pub(super) struct Attachment {
    pub(super) device: DeviceRef,
    pub(super) access: Arc<DeviceAccess>,
    pub(super) driver: Weak<Driver>,
    session: Uuid,
}

impl Attachment {
    /// Both attachment changes and manual requests hold the session attachment lock.
    pub(super) fn rebind(
        &mut self,
        driver: &Arc<Driver>,
        device: DeviceRef,
        access: Arc<DeviceAccess>,
    ) -> Result<(), String> {
        let next = Self::new(driver, device, access, self.session);
        let owner = self.access.state().owner.clone();
        if let Some(owner) = owner.filter(|o| o.session == self.session) {
            next.access.set_manual(self.session, true, owner.client)?;
        }
        *self = next;
        Ok(())
    }

    /// Bind while holding the device's operations lock, so a last-viewer
    /// cleanup either finishes first or sees the new viewer.
    pub(super) fn new(
        driver: &Arc<Driver>,
        device: DeviceRef,
        access: Arc<DeviceAccess>,
        session: Uuid,
    ) -> Self {
        access.state().viewers.insert(session);
        Self {
            device,
            access,
            driver: Arc::downgrade(driver),
            session,
        }
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        {
            let mut state = self.access.state();
            state.viewers.remove(&self.session);
            if state
                .owner
                .as_ref()
                .is_some_and(|owner| owner.session == self.session)
            {
                state.owner = None;
                state.revision = state.revision.wrapping_add(1);
                self.access.notify();
            }
            if !state.viewers.is_empty() {
                return;
            }
        }
        let Some(driver) = self.driver.upgrade() else {
            return;
        };
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (device, access) = (self.device.clone(), self.access.clone());
        runtime.spawn(async move {
            access.cleanup_if_unused(&driver, &device).await;
        });
    }
}
