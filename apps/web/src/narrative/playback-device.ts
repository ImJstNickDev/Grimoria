import { newCommandId } from '../game/command';

// One identifier per open client, including switches between ordinary and forced surfaces.
export const deviceId = newCommandId();
let serial = 0;
export const nextSerial = () => ++serial;
