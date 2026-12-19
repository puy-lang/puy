// ===== The event queue (docs/spec/stdlib/Puy.IO.Rpc/Http.md 6) =====

type
  // An event queued for an HTTP client: its number in the client's queue (from 1), the name of
  // the notification and its CBOR body.
  TRpcEvent = record
    Seq: UInt64;
    Method: string;
    Body: TBytes;
  end;

  // What a Take gives: the client's ID (new or the same), the events in order, and whether some
  // were lost since the last Take (dropped when the queue overflowed, or the ID was given anew).
  TRpcEventBatch = record
    ClientId: string;
    Events: TArray<TRpcEvent>;
    Missed: Boolean;
  end;

  // The queue has no room for a new client (an HTTP entry answers 503).
  ERpcQueueFull = class(Exception);

  // The queues of the HTTP clients, by (identity, client ID). The standard one is in memory
  // (TRpcMemoryEventQueue); a queue in a shared store implements this.
  IRpcEventQueue = interface
    // Gives a new ID (and an empty queue) when ClientId is '' or unknown under Identity, else
    // forgets the events up to After and gives the oldest MaxCount of the rest. Either way the
    // client's time limit starts again. ERpcQueueFull when there is no room for a new client.
    function Take(
      const Identity, ClientId: string;
      After: UInt64;
      MaxCount: Integer
    ): TRpcEventBatch;
    // Queues an event for the client (False for an unknown one); an overflow drops the oldest.
    function Push(const Identity, ClientId, Method: string; const Body: TBytes): Boolean;
    // The live clients under Identity, the oldest ID first.
    function Clients(const Identity: string): TArray<string>;
    // Forgets the client and its queue (nothing for an unknown one).
    procedure Remove(const Identity, ClientId: string);
  end;

  // The limits of TRpcMemoryEventQueue (Http.md 6.2).
  TRpcEventQueueOptions = record
    // The events a client's queue holds; an overflow drops the oldest
    MaxEvents: Integer;
    // The clients of the queue; no new ID beyond it (ERpcQueueFull)
    MaxClients: Integer;
    // The clients under one identity other than ''; a new ID beyond it drops the one whose last
    // Take is the oldest
    MaxClientsPerIdentity: Integer;
    // Milliseconds after its last Take at which a client and its queue are dropped
    ClientTimeout: Integer;
    class function Default: TRpcEventQueueOptions; static;
  end;

  // The event queue in memory, for one process. Its operations do not wait, so the tasks of an
  // isolate cannot interleave in them. Time is read from the monotonic clock (TStopwatch), and
  // the clients past their time are dropped by Take, Push and Clients (no task in the back).
  TRpcMemoryEventQueue = class(TRefObject, IRpcEventQueue)
  private
    type
      TClient = class(TRefObject)
      public
        Identity: string;
        Id: string;
        Events: TQueue<TRpcEvent>;
        // The number of the next event (from 1)
        NextSeq: UInt64;
        // Events were dropped since the last Take
        Missed: Boolean;
        // When the last Take was (milliseconds of the queue's clock)
        LastTake: Int64;
        constructor Create(const AIdentity, AId: string; Now: Int64);
        destructor Destroy; override;
      end;
  private
    FOptions: TRpcEventQueueOptions;
    // The clients by ID
    FClients: TDictionary<string, TClient>;
    // The clients of each identity, the oldest ID first
    FByIdentity: TDictionary<string, TList<TClient>>;
    // No later than the earliest time a client runs out: no sweep drops anything before then
    FNextSweep: Int64;
    procedure Init(const Options: TRpcEventQueueOptions);
    function Now: Int64;
    procedure Sweep(At: Int64);
    function Find(const Identity, ClientId: string): TClient;
    procedure Drop(Client: TClient);
    function NewClient(const Identity: string; At: Int64): TClient;
  public
    constructor Create; overload;
    constructor Create(const Options: TRpcEventQueueOptions); overload;
    destructor Destroy; override;
    function Take(
      const Identity, ClientId: string;
      After: UInt64;
      MaxCount: Integer
    ): TRpcEventBatch;
    function Push(const Identity, ClientId, Method: string; const Body: TBytes): Boolean;
    function Clients(const Identity: string): TArray<string>;
    procedure Remove(const Identity, ClientId: string);
  end;
