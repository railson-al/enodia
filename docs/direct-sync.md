# Direct sync

Your devices can exchange changes with each other without any server. Both must be on,
unlocked and able to reach each other. A device that is off catches up when it meets any
other device of the group.

## Set up

1. On the first device: **Sync & Devices → Sync without a server…**
2. There: **Add a device…**. It shows addresses and a one-use code.
3. On the other device: **Join my other device…**, with any one of those addresses and the code.
4. Compare the number on both screens, then accept on the first device.

## Network

Enodia listens on one UDP port, the number after the colon in the address. It does not
change, so a firewall needs one rule, for example `sudo ufw allow from 192.168.0.0/24 to any port 41000 proto udp`.

Nothing is announced on the network and no port is opened on your router. Devices on
different networks need one of these:

- a VPN between them: use the VPN address;
- a port you forward yourself: enter the public address under **Address…**;
- a relay: run [`iroh-relay`](https://docs.rs/iroh-relay) 1.7 with TLS and enter its
  address under **Relay…** on every device. It sees which devices talk and when, not what
  they say. Enodia has no default relay.

## Peer unreachable

- Is the other device on, with its vault unlocked and direct sync turned on?
- Did its address change? Compare it with **Address…**.
- Does a firewall on either side block the UDP port?

Your changes are saved meanwhile. If devices are rarely on together, use a
[server](self-hosting.md) as well; both can be active at once.
