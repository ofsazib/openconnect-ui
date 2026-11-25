//! macOS adapter.

use winit::error::EventLoopError;
use winit::event_loop::EventLoop;
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};

use crate::ui::tray::UserEvent;

/// The main-thread event loop, with the accessory activation policy (no Dock icon when run
/// outside the bundle; the bundle's `LSUIElement` does the same inside it).
pub fn event_loop() -> Result<EventLoop<UserEvent>, EventLoopError> {
    EventLoop::with_user_event()
        .with_activation_policy(ActivationPolicy::Accessory)
        .build()
}
