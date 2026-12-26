// The test server's socket (packages/playwright/src/isomorphic/testServerInterface.ts).

export type ServerEvent = { method: string; params: any };

/** Calls the server, and calls again once it is back when it went away. */
export class Connection {
  private socket: WebSocket | undefined;
  private lastId = 0;
  private calls = new Map<number, { resolve: (result: any) => void; reject: (error: Error) => void }>();

  constructor(
    private url: string,
    private on: { event: (event: ServerEvent) => void; open: () => void; closed: () => void },
  ) {
    this.connect();
  }

  private connect() {
    const socket = new WebSocket(this.url);
    this.socket = socket;
    socket.onopen = () => this.on.open();
    socket.onmessage = message => this.receive(JSON.parse(message.data));
    socket.onclose = () => {
      for (const call of this.calls.values()) call.reject(new Error('The test server is gone'));
      this.calls.clear();
      this.on.closed();
      setTimeout(() => this.connect(), 1000);
    };
  }

  private receive(message: any) {
    if (message.id === undefined) return this.on.event(message);
    const call = this.calls.get(message.id);
    this.calls.delete(message.id);
    if (message.error) call?.reject(new Error(message.error));
    else call?.resolve(message.result);
  }

  call(method: string, params: object = {}): Promise<any> {
    const { socket } = this;
    if (socket?.readyState !== WebSocket.OPEN) return Promise.reject(new Error('The test server is not there'));
    const id = ++this.lastId;
    return new Promise((resolve, reject) => {
      this.calls.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }
}
