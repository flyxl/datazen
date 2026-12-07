//! Wrap the entry point used by Rune, keeping Winit's windows and active event
//! loop types intact for callers that share them with other dependencies.

use std::ops::{Deref, DerefMut};

use winit_upstream::{
    application::ApplicationHandler,
    error::EventLoopError,
    event::{DeviceEvent, DeviceId, StartCause, WindowEvent},
    window::WindowId,
};

pub use winit_upstream::event_loop::*;

pub struct EventLoop<T: 'static>(winit_upstream::event_loop::EventLoop<T>);

impl<T: 'static> EventLoop<T> {
    pub fn with_user_event() -> EventLoopBuilder<T> {
        EventLoopBuilder(winit_upstream::event_loop::EventLoop::with_user_event())
    }

    pub fn run_app<A: ApplicationHandler<T>>(self, app: &mut A) -> Result<(), EventLoopError> {
        let result = self.0.run_app(&mut ForwardEvents(app));
        crate::close_request::clear();
        result
    }
}

impl EventLoop<()> {
    pub fn new() -> Result<Self, EventLoopError> {
        Self::builder().build()
    }

    pub fn builder() -> EventLoopBuilder<()> {
        Self::with_user_event()
    }
}

impl<T: 'static> Deref for EventLoop<T> {
    type Target = winit_upstream::event_loop::EventLoop<T>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub struct EventLoopBuilder<T: 'static>(winit_upstream::event_loop::EventLoopBuilder<T>);

impl<T: 'static> EventLoopBuilder<T> {
    pub fn build(&mut self) -> Result<EventLoop<T>, EventLoopError> {
        self.0.build().map(EventLoop)
    }
}

impl<T: 'static> Deref for EventLoopBuilder<T> {
    type Target = winit_upstream::event_loop::EventLoopBuilder<T>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T: 'static> DerefMut for EventLoopBuilder<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

struct ForwardEvents<'a, A>(&'a mut A);

impl<T: 'static, A: ApplicationHandler<T>> ApplicationHandler<T> for ForwardEvents<'_, A> {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        self.0.new_events(event_loop, cause);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.0.resumed(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: T) {
        self.0.user_event(event_loop, event);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if !crate::close_request::intercept(window_id, &event) {
            self.0.window_event(event_loop, window_id, event);
        }
    }

    fn device_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        device_id: DeviceId,
        event: DeviceEvent,
    ) {
        self.0.device_event(event_loop, device_id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.0.about_to_wait(event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.0.suspended(event_loop);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.0.exiting(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.0.memory_warning(event_loop);
    }
}
