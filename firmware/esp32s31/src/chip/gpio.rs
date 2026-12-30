//! The ESP32-S31's pins under embassy-rp's names, which the shared modules use.

use esp_hal::gpio::{self, InputConfig, InputPin, OutputConfig, OutputPin};

pub use esp_hal::gpio::Level;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    None,
    Up,
    Down,
}

fn input_config(pull: Pull) -> InputConfig {
    InputConfig::default().with_pull(match pull {
        Pull::None => gpio::Pull::None,
        Pull::Up => gpio::Pull::Up,
        Pull::Down => gpio::Pull::Down,
    })
}

/// Input or output, by turns: starts as an input without a pull.
pub struct Flex<'d>(gpio::Flex<'d>);

impl<'d> Flex<'d> {
    pub fn new(pin: impl InputPin + OutputPin + 'd) -> Self {
        let mut f = Flex(gpio::Flex::new(pin));
        f.0.apply_output_config(&OutputConfig::default());
        f.set_as_input();
        f.set_pull(Pull::None);
        f
    }

    pub fn set_pull(&mut self, pull: Pull) {
        self.0.apply_input_config(&input_config(pull));
    }

    pub fn set_as_input(&mut self) {
        self.0.set_output_enable(false);
        self.0.set_input_enable(true);
    }

    pub fn set_as_output(&mut self) {
        self.0.set_output_enable(true);
    }

    pub fn set_low(&mut self) {
        self.0.set_low();
    }

    pub fn set_level(&mut self, level: Level) {
        self.0.set_level(level);
    }

    pub fn is_low(&self) -> bool {
        self.0.is_low()
    }

    pub async fn wait_for_low(&mut self) {
        self.0.wait_for_low().await;
    }
}

pub struct Input<'d>(gpio::Input<'d>);

impl<'d> Input<'d> {
    pub fn new(pin: impl InputPin + 'd, pull: Pull) -> Self {
        Input(gpio::Input::new(pin, input_config(pull)))
    }

    pub fn is_low(&self) -> bool {
        self.0.is_low()
    }

    pub fn is_high(&self) -> bool {
        self.0.is_high()
    }

    pub async fn wait_for_low(&mut self) {
        self.0.wait_for_low().await;
    }

    pub async fn wait_for_high(&mut self) {
        self.0.wait_for_high().await;
    }
}

pub struct Output<'d>(gpio::Output<'d>);

impl<'d> Output<'d> {
    pub fn new(pin: impl OutputPin + 'd, level: Level) -> Self {
        Output(gpio::Output::new(pin, level, OutputConfig::default()))
    }

    pub fn set_high(&mut self) {
        self.0.set_high();
    }

    pub fn set_low(&mut self) {
        self.0.set_low();
    }

    pub fn set_level(&mut self, level: Level) {
        self.0.set_level(level);
    }
}
