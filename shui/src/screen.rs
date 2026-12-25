use std::rc::Rc;

use glow::HasContext;
use retroflux_ui::{Element, Frame, GlesRenderer, Ui, Viewport};
use sdl2::{
    EventPump,
    joystick::Joystick,
    video::{GLContext, GLProfile, SwapInterval, Window},
};

use crate::{
    Result,
    input::{self, Input},
};

// Drop the renderer while its window and current context are still alive.
pub struct Screen {
    renderer: GlesRenderer,
    _context: GLContext,
    window: Window,
    ui: Ui,
    viewport: Viewport,
    events: EventPump,
    stick: Option<Joystick>,
    rg40xxv: bool,
}

pub fn ui() -> Ui {
    const FONT: &[u8] =
        include_bytes!("../../../retroflux/crates/retroflux-ui/fonts/InterTight.ttf");
    Ui::with_font("Inter Tight", FONT.to_vec())
}

impl Screen {
    pub fn new(fullscreen: bool, interactive: bool) -> Result<Self> {
        sdl2::hint::set("SDL_VIDEO_X11_FORCE_EGL", "1");
        sdl2::hint::set("SDL_VIDEO_FORCE_EGL", "1");
        let sdl = sdl2::init()?;
        let video = sdl.video()?;
        let attributes = video.gl_attr();
        attributes.set_context_profile(GLProfile::GLES);
        attributes.set_context_version(2, 0);
        attributes.set_double_buffer(true);
        attributes.set_depth_size(0);
        let mut builder = video.window("Retroflux", 1024, 768);
        builder.opengl().position_centered();
        if fullscreen {
            builder.fullscreen_desktop();
            sdl.mouse().show_cursor(false);
        }
        let window = builder.build()?;
        let context = window.gl_create_context()?;
        window.gl_make_current(&context)?;
        let (width, height) = window.drawable_size();
        let viewport = Viewport::new(width, height, 480., 1.).ok_or("empty SDL surface")?;
        let _ = video.gl_set_swap_interval(SwapInterval::VSync);
        // SAFETY: SDL resolves functions for this thread's current GLES context.
        let gl =
            unsafe { glow::Context::from_loader_function(|s| video.gl_get_proc_address(s).cast()) };
        if !gl.version().is_embedded || gl.version().major < 2 {
            return Err("expected GLES 2 or newer".into());
        }
        // SAFETY: Screen keeps this context current through renderer drop, with
        // default pixel unpack state. No other code uses its GL objects.
        let renderer = unsafe { GlesRenderer::new(Rc::new(gl))? };
        let rg40xxv = std::env::var("RETROFLUX_DEVICE").as_deref() == Ok("rg40xxv");
        let stick = if interactive {
            let joysticks = sdl.joystick()?;
            (0..joysticks.num_joysticks()?)
                .filter_map(|i| joysticks.open(i).ok())
                .find(|stick| !rg40xxv || stick.name().contains("ANBERNIC-keys"))
        } else {
            None
        };
        if interactive && fullscreen && stick.is_none() {
            return Err("missing handheld controller".into());
        }
        let events = sdl.event_pump()?;
        let ui = ui();
        Ok(Self {
            renderer,
            _context: context,
            window,
            ui,
            viewport,
            events,
            stick,
            rg40xxv,
        })
    }

    pub fn draw<M>(&mut self, root: Element<'_, M>) -> Result<Frame<M>> {
        let frame = self.ui.layout(self.viewport, root);
        self.renderer.draw(&mut self.ui, &frame)?;
        self.window.gl_swap_window();
        Ok(frame)
    }

    pub fn poll(&mut self) -> Option<Input> {
        let id = self.stick.as_ref().map(Joystick::instance_id);
        self.events
            .poll_iter()
            .find_map(|event| input::input(event, id, self.rg40xxv))
    }
}
