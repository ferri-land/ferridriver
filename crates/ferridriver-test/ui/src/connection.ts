// The socket of the test server.

import type { Calls, ServerEvent } from './wire';

type Answer = { id: number; result?: unknown; error?: string };

type Pending = { resolve: (result: unknown) => void; reject: (error: Error) => void };

type Listeners = { event: (event: ServerEvent) => void; open: () => void; closed: () => void };

const RETRY_MS = 1000;

/** Calls the server, and calls again once it is back when it went away. */
export class Connection {
  private socket: WebSocket | undefined;
  private lastId = 0;
  private pending = new Map<number, Pending>();

  constructor(
    private readonly url: string,
    private readonly on: Listeners,
  ) {
    this.connect();
  }

  private connect() {
    const socket = new WebSocket(this.url);
    this.socket = socket;
    socket.onopen = () => this.on.open();
    socket.onmessage = ({ data }: MessageEvent<string>) => this.receive(JSON.parse(data) as Answer | ServerEvent);
    socket.onclose = () => {
      for (const call of this.pending.values()) call.reject(new Error('The test server is gone'));
      this.pending.clear();
      this.on.closed();
      setTimeout(() => this.connect(), RETRY_MS);
    };
  }

  private receive(message: Answer | ServerEvent) {
    if (!('id' in message)) return this.on.event(message);
    const call = this.pending.get(message.id);
    this.pending.delete(message.id);
    if (message.error) call?.reject(new Error(message.error));
    else call?.resolve(message.result);
  }

  call<Name extends keyof Calls>(method: Name, params: Calls[Name][0]): Promise<Calls[Name][1]> {
    const socket = this.socket;
    if (socket?.readyState !== WebSocket.OPEN) return Promise.reject(new Error('The test server is not there'));
    const id = ++this.lastId;
    return new Promise<unknown>((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params }));
    }) as Promise<Calls[Name][1]>;
  }
}
