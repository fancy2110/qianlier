use std::{
    sync::{
        Arc, Mutex,
        mpsc::{Sender, channel},
    },
    thread,
};

use anyhow::Error;
use pcap::Device;
use tracing::{error, info};

use crate::service::{Message, device::DeviceInfo};

pub(crate) struct CoreService {
    // Service fields
    pub(crate) devices: Mutex<Vec<DeviceInfo>>,
    tx: Sender<Message>,
}

impl CoreService {
    pub fn init() -> Arc<Self> {
        let (tx, rx) = channel();
        let service = Arc::new(CoreService {
            devices: Mutex::new(vec![]),
            tx: tx,
        });

        // Clone the Arc for use in the thread
        let service_clone = Arc::clone(&service);
        thread::spawn(move || {
            loop {
                let cmd = rx.recv().unwrap();
                println!("Command: {:?}", cmd); //process commands here

                match cmd {
                    Message::Init => {
                        // Initialize service
                        if let Err(err) = service_clone.fetch_devices() {
                            error!("Failed to fetch devices: {}", err);
                        }
                    }
                    Message::Connect(_) => {
                        // Connect to service
                    }
                    Message::Disconnect => {
                        // Disconnect from service
                    }
                    Message::Refresh => {}
                }
            }
        });

        service.send(Message::Init);
        service
    }

    pub fn send(&self, message: Message) {
        if let Err(err) = self.tx.send(message) {
            error!("Failed to send message: {}", err);
        }
    }

    /// Start the service.
    pub fn connect(&self) {}

    pub fn disconnect(&self) {}

    fn fetch_devices(&self) -> Result<(), Error> {
        let os_devices = Device::list()?;

        let mut devices = self.devices.lock().map_err(|err| {
            let msg = format!("Failed to lock devices: {}", err);
            error!("{}", msg);
            anyhow::anyhow!(msg)
        })?;

        // Clear existing devices and add new ones
        devices.clear();

        for dev in os_devices {
            let my_dev = DeviceInfo::from_pcap_device(dev);
            info!("Added device: {}", my_dev);
            devices.push(my_dev);
        }

        Ok(())
    }
}
