type
  // One event of a stream.
  TServerSentEvent = record
    // The type of the event: the writer leaves it out when empty; the reader gives 'message'.
    Event: string;
    // The text of the event; the writer puts each of its lines in a data field.
    Data: string;
    // The event ID: the writer leaves it out when empty; the reader gives the last ID read.
    Id: string;
    // The reconnection time in milliseconds: the writer leaves it out when -1; the reader gives
    // the one the event carried, or -1.
    Retry: Integer;
    class function Create(
      const Data: string;
      const Event: string = '';
      const Id: string = ''
    ): TServerSentEvent; static;
  end;

  // A violation of a limit of TEventStreamReader.
  EEventStreamError = class(Exception);

  // Writes events to a stream, each at once in one write; one task at a time (a lock).
  TEventStreamWriter = class(TRefObject)
  private
    FStream: TStream;
    FLock: TMutex;
    procedure WriteText(const Text: string);
  public
    constructor Create(const Stream: TStream);
    procedure Send(const Data: string; const Event: string = ''; const Id: string = ''); overload;
    procedure Send(const E: TServerSentEvent); overload;
    // A comment line (`: Text`), which the reader skips: a keep-alive, for one.
    procedure Comment(const Text: string);
  end;
