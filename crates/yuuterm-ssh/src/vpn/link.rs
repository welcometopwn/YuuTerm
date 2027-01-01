use smoltcp::{
    phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken},
    time::Instant,
};
use std::collections::VecDeque;
const BURST: usize = 16;

#[derive(Default)]
pub(super) struct Link {
    pub mtu: usize,
    pub incoming: VecDeque<Vec<u8>>,
    pub outgoing: VecDeque<Vec<u8>>,
}
pub(super) struct Packet(Vec<u8>);
pub(super) struct Queue<'a>(&'a mut VecDeque<Vec<u8>>);

impl RxToken for Packet {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}
impl TxToken for Queue<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut bytes = vec![0; len];
        let result = f(&mut bytes);
        self.0.push_back(bytes);
        result
    }
}
impl Device for Link {
    type RxToken<'a> = Packet;
    type TxToken<'a> = Queue<'a>;
    fn capabilities(&self) -> DeviceCapabilities {
        let mut cap = DeviceCapabilities::default();
        cap.medium = Medium::Ip;
        cap.max_transmission_unit = self.mtu;
        cap
    }
    fn receive(&mut self, _: Instant) -> Option<(Packet, Queue<'_>)> {
        if self.outgoing.len() >= BURST {
            return None;
        }
        Some((
            Packet(self.incoming.pop_front()?),
            Queue(&mut self.outgoing),
        ))
    }
    fn transmit(&mut self, _: Instant) -> Option<Queue<'_>> {
        (self.outgoing.len() < BURST).then_some(Queue(&mut self.outgoing))
    }
}
