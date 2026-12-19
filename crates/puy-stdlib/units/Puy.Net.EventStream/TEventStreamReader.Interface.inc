type
  TEventStreamReader = class;

  TEventStreamEnumerator = record
  private
    FReader: TEventStreamReader;
    FCurrent: TServerSentEvent;
  public
    function MoveNext: Boolean;
    property Current: TServerSentEvent read FCurrent;
  end;

  // Reads the events of a stream one at a time (the parsing of the WHATWG HTML standard).
  TEventStreamReader = class(TRefObject)
  private
    FStream: TStream;
    FBuffer: TBytes;
    FStart: Integer;
    FStop: Integer;
    // The bytes of the line being read, before its end
    FLine: TBytes;
    FLineCount: Integer;
    // The last line ended with CR: a LF right after it belongs to that end
    FAfterCR: Boolean;
    FFirstLine: Boolean;
    FEnded: Boolean;
    FFailed: Boolean;
    FLastEventId: string;
    FRetry: Integer;
    FMaxLineSize: Integer;
    FMaxEventSize: Integer;
    procedure SetMaxLineSize(Value: Integer);
    procedure SetMaxEventSize(Value: Integer);
    procedure AddToLine(Start, Count: Integer);
    function ReadLine: Boolean;
    procedure Fail(const Msg: string);
  public
    constructor Create(const Stream: TStream);
    // Reads the next event; False at the end of the stream (an event cut off there is dropped).
    function Next(out E: TServerSentEvent): Boolean;
    function GetEnumerator: TEventStreamEnumerator;
    // The ID of the last event read ('' before any).
    property LastEventId: string read FLastEventId;
    // The last reconnection time read in milliseconds (-1 before any).
    property Retry: Integer read FRetry;
    // The longest line in bytes, its end left out (65536 by default).
    property MaxLineSize: Integer read FMaxLineSize write SetMaxLineSize;
    // The largest data of one event in bytes (1048576 by default).
    property MaxEventSize: Integer read FMaxEventSize write SetMaxEventSize;
  end;
