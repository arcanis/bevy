use rodio::{
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait, StreamTrait},
        BufferSize, Device, FromSample, SampleFormat, SizedSample, StreamConfig,
        SupportedStreamConfig, I24, U24,
    },
    mixer::{mixer, Mixer, MixerSource},
    stream::supported_output_configs,
    ChannelCount, DeviceSinkError, Sample, SampleRate,
};
use tracing::error;

pub(crate) struct OutputStream {
    mixer: Mixer,
    stream: cpal::Stream,
}

impl OutputStream {
    pub(crate) fn open_default() -> Result<Self, DeviceSinkError> {
        let host = cpal::default_host();

        host.default_output_device()
            .ok_or(DeviceSinkError::NoDevice)
            .and_then(|device| Self::open_preferred(&device))
            .or_else(|original_err| {
                let devices = match host.output_devices() {
                    Ok(devices) => devices,
                    Err(err) => {
                        error!("error getting list of output devices: {err}");
                        return Err(original_err);
                    }
                };

                devices
                    .filter(|device| {
                        device.description().is_ok_and(|description| {
                            description.driver().is_some_and(|driver| driver != "null")
                        })
                    })
                    .find_map(|device| Self::open_preferred_or_supported(&device).ok())
                    .ok_or(original_err)
            })
    }

    fn open_preferred(device: &Device) -> Result<Self, DeviceSinkError> {
        let config = device
            .default_output_config()
            .map_err(DeviceSinkError::DefaultSinkConfigError)?;
        let buffer_size = BufferSize::Fixed(nearest_power_of_two(config.sample_rate() / 20));

        Self::open(device, config, buffer_size)
    }

    fn open_preferred_or_supported(device: &Device) -> Result<Self, DeviceSinkError> {
        Self::open_preferred(device).or_else(|original_err| {
            supported_output_configs(device)?
                .find_map(|config| Self::open(device, config, BufferSize::Default).ok())
                .ok_or(original_err)
        })
    }

    fn open(
        device: &Device,
        config: SupportedStreamConfig,
        buffer_size: BufferSize,
    ) -> Result<Self, DeviceSinkError> {
        let sample_format = config.sample_format();
        let config = StreamConfig {
            buffer_size,
            ..config.config()
        };
        let (mixer, source) = mixer(
            ChannelCount::new(config.channels).expect("cpal configs have at least one channel"),
            SampleRate::new(config.sample_rate).expect("cpal configs have a non-zero sample rate"),
        );

        let build = match sample_format {
            SampleFormat::F32 => build_stream::<f32>,
            SampleFormat::F64 => build_stream::<f64>,
            SampleFormat::I8 => build_stream::<i8>,
            SampleFormat::I16 => build_stream::<i16>,
            SampleFormat::I24 => build_stream::<I24>,
            SampleFormat::I32 => build_stream::<i32>,
            SampleFormat::I64 => build_stream::<i64>,
            SampleFormat::U8 => build_stream::<u8>,
            SampleFormat::U16 => build_stream::<u16>,
            SampleFormat::U24 => build_stream::<U24>,
            SampleFormat::U32 => build_stream::<u32>,
            SampleFormat::U64 => build_stream::<u64>,
            _ => return Err(DeviceSinkError::UnsupportedSampleFormat),
        };
        let stream = build(device, config, source).map_err(DeviceSinkError::BuildError)?;
        stream.play().map_err(DeviceSinkError::PlayError)?;

        Ok(Self { mixer, stream })
    }

    pub(crate) fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    pub(crate) fn play(&self) -> Result<(), cpal::Error> {
        self.stream.play()
    }

    pub(crate) fn pause(&self) -> Result<(), cpal::Error> {
        self.stream.pause()
    }
}

fn build_stream<T: SizedSample + FromSample<Sample>>(
    device: &Device,
    config: StreamConfig,
    mut source: MixerSource,
) -> Result<cpal::Stream, cpal::Error> {
    device.build_output_stream(
        config,
        move |buffer: &mut [T], _| {
            for sample in buffer {
                *sample = source.next().map_or(T::EQUILIBRIUM, T::from_sample);
            }
        },
        |err| error!("audio stream error: {err}"),
        None,
    )
}

fn nearest_power_of_two(n: u32) -> u32 {
    let next = n.next_power_of_two();
    let previous = next / 2;

    if previous > 0 && n - previous <= next - n {
        previous
    } else {
        next
    }
}
