unit Puy.IO.Messages;

// Connections that send and receive whole messages, and TMessageStream, which delimits
// messages on any stream (or a pair of one-way streams) with a greeting and length prefixes.
// TMessageStream reads through a buffer of its own, and hands out a message already in it
// without waiting (IBufferedMessageConnection).
// See docs/spec/stdlib/Puy.IO.Messages/README.md.

interface

uses
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

type
  IMessageConnection = interface
    procedure SendMessage(const Data: TBytes);
    function ReceiveMessage(out Data: TBytes): Boolean;
    procedure CloseSend;
    procedure Close;
  end;

  // A connection that can hand out a message it has already read, without waiting.
  IBufferedMessageConnection = interface(IMessageConnection)
    function TryReceiveMessage(out Data: TBytes): Boolean;
    // Whether the end of messages has been received (by ReceiveMessage or TryReceiveMessage)
    function EndReceived: Boolean;
  end;

  EMessageStreamError = class(EStreamError);

  TMessageStreamOptions = record
    MaxMessageSize: Integer;
    class function Default: TMessageStreamOptions; static;
  end;

  TMessageStream = class(TRefObject, IBufferedMessageConnection)
  private
    FReader: TStream;
    // The bytes read and not received yet: FInput[FInStart .. FInEnd - 1]
    FInput: TBytes;
    FInStart: Integer;
    FInEnd: Integer;
    FWriter: TStream;
    FMaxMessageSize: Integer;
    FSendLock: TMutex;
    FReceiveLock: TMutex;
    FSenders: Integer;
    FReceivers: Integer;
    FGreetingSent: Boolean;
    FGreetingRead: Boolean;
    FEndSent: Boolean;
    FEndReceived: Boolean;
    FSendBroken: Boolean;
    FReceiveBroken: Boolean;
    FClosed: Boolean;
    procedure Setup(const ReadStream, WriteStream: TStream; const Options: TMessageStreamOptions);
    procedure CheckSendUsable;
    procedure CheckReceiveUsable;
    procedure WriteFrame(const Frame: TBytes);
    procedure SendLocked(const Frame: TBytes);
    procedure SendGreetingIfNeeded;
    function Buffered(Count: Integer; Wait: Boolean): Boolean;
    function InputByte(Offset: Integer): Byte;
    procedure FailReceive(const Msg: string);
    function ParseGreeting(Wait: Boolean): Boolean;
    function ParseFrame(Wait: Boolean; out Data: TBytes; out Ended: Boolean): Boolean;
    function ReceiveLocked(out Data: TBytes): Boolean;
  public
    constructor Create(const Stream: TStream); overload;
    constructor Create(const Stream: TStream; const Options: TMessageStreamOptions); overload;
    constructor Create(const ReadStream, WriteStream: TStream); overload;
    constructor Create(
      const ReadStream, WriteStream: TStream;
      const Options: TMessageStreamOptions
    ); overload;
    destructor Destroy; override;
    procedure SendMessage(const Data: TBytes);
    function ReceiveMessage(out Data: TBytes): Boolean;
    function TryReceiveMessage(out Data: TBytes): Boolean;
    function EndReceived: Boolean;
    procedure CloseSend;
    procedure Close;
    property MaxMessageSize: Integer read FMaxMessageSize;
  end;

implementation

const
  // The greeting: 'PUYM', the version (2 bytes, big-endian) and 2 reserved bytes.
  GreetingMagic = 'PUYM';
  GreetingSize = 8;
  ProtocolVersion = 1;
  // The kinds of the frames after the greeting.
  KindData = 0;
  KindEnd = 1;
  // The kind byte and the 4-byte big-endian length of a data frame.
  DataHeaderSize = 5;
  DefaultMaxMessageSize = 16 * 1024 * 1024;
  // The bytes a read asks the stream for at least; a larger buffer made for one long message
  // is dropped once it is received.
  ReadChunkSize = 16 * 1024;

function MakeGreeting: TBytes;
begin
  SetLength(Result, GreetingSize);
  for var I := 1 to Length(GreetingMagic) do
    Result[I - 1] := Ord(GreetingMagic[I]);
  Result[4] := Byte(ProtocolVersion shr 8);
  Result[5] := Byte(ProtocolVersion and $FF);
  Result[6] := 0;
  Result[7] := 0;
end;

// Default inside the record names TMessageStreamOptions.Default.
function ZeroMessageStreamOptions: TMessageStreamOptions;
begin
  Result := Default(TMessageStreamOptions);
end;

class function TMessageStreamOptions.Default: TMessageStreamOptions;
begin
  Result := ZeroMessageStreamOptions;
  Result.MaxMessageSize := DefaultMaxMessageSize;
end;

constructor TMessageStream.Create(const Stream: TStream);
begin
  inherited Create;
  Setup(Stream, Stream, TMessageStreamOptions.Default);
end;

constructor TMessageStream.Create(const Stream: TStream; const Options: TMessageStreamOptions);
begin
  inherited Create;
  Setup(Stream, Stream, Options);
end;

constructor TMessageStream.Create(const ReadStream, WriteStream: TStream);
begin
  inherited Create;
  Setup(ReadStream, WriteStream, TMessageStreamOptions.Default);
end;

constructor TMessageStream.Create(
  const ReadStream, WriteStream: TStream;
  const Options: TMessageStreamOptions
);
begin
  inherited Create;
  Setup(ReadStream, WriteStream, Options);
end;

procedure TMessageStream.Setup(
  const ReadStream, WriteStream: TStream;
  const Options: TMessageStreamOptions
);
begin
  if (ReadStream = nil) or (WriteStream = nil) then
    raise EArgumentNilException.Create('TMessageStream.Create: the stream is nil');
  if Options.MaxMessageSize < 1 then
    raise EArgumentOutOfRangeException.Create(
      'TMessageStream.Create: MaxMessageSize must be 1 or more'
    );
  // A whole frame (DataHeaderSize + MaxMessageSize) must fit in the buffer, an array of bytes
  if Options.MaxMessageSize > High(Integer) - DataHeaderSize then
    raise EArgumentOutOfRangeException.Create(
      'TMessageStream.Create: MaxMessageSize must be ' + IntToStr(High(Integer) - DataHeaderSize) +
          ' or less'
    );
  FReader := ReadStream;
  FWriter := WriteStream;
  FMaxMessageSize := Options.MaxMessageSize;
  FSendLock := TMutex.Create;
  FReceiveLock := TMutex.Create;
end;

destructor TMessageStream.Destroy;
begin
  Close;
  inherited Destroy;
end;

procedure TMessageStream.CheckSendUsable;
begin
  if FClosed then
    raise EMessageStreamError.Create('the message stream is closed');
  if FSendBroken then
    raise EMessageStreamError.Create('the message stream is broken: an earlier send failed');
  if FEndSent then
    raise EMessageStreamError.Create('the sending side of the message stream is closed');
end;

procedure TMessageStream.CheckReceiveUsable;
begin
  if FClosed then
    raise EMessageStreamError.Create('the message stream is closed');
  if FReceiveBroken then
    raise EMessageStreamError.Create('the message stream is broken: an earlier receive failed');
end;

// Writes one frame (with the greeting in front when it is not sent yet). A failure part way
// leaves the peer in the middle of a frame, so it marks the sending side broken.
procedure TMessageStream.WriteFrame(const Frame: TBytes);
begin
  var Bytes := Frame;
  if not FGreetingSent then
  begin
    var Greeting := MakeGreeting;
    SetLength(Bytes, GreetingSize + Length(Frame));
    BytesCopy(Bytes, 0, Greeting, 0, GreetingSize);
    BytesCopy(Bytes, GreetingSize, Frame, 0, Length(Frame));
  end;
  try
    FWriter.WriteBuffer(Bytes, Length(Bytes));
  except
    FSendBroken := True;
    raise;
  end;
  FGreetingSent := True;
end;

// Runs WriteFrame under the send lock. FSenders counts the tasks writing or waiting to write,
// so that Close does not put the end of messages in the middle of their frames.
procedure TMessageStream.SendLocked(const Frame: TBytes);
begin
  Inc(FSenders);
  try
    FSendLock.Acquire;
    try
      CheckSendUsable;
      WriteFrame(Frame);
    finally
      FSendLock.Release;
    end;
  finally
    Dec(FSenders);
  end;
end;

// A receive sends this side's greeting first, so that two sides that both start by
// receiving do not wait for each other.
procedure TMessageStream.SendGreetingIfNeeded;
begin
  if FGreetingSent or FEndSent or FSendBroken then
    Exit;
  Inc(FSenders);
  try
    FSendLock.Acquire;
    try
      if not FGreetingSent and not FEndSent and not FSendBroken and not FClosed then
      begin
        var Greeting := MakeGreeting;
        try
          FWriter.WriteBuffer(Greeting, Length(Greeting));
        except
          FSendBroken := True;
          raise;
        end;
        FGreetingSent := True;
      end;
    finally
      FSendLock.Release;
    end;
  finally
    Dec(FSenders);
  end;
end;

procedure TMessageStream.SendMessage(const Data: TBytes);
begin
  CheckSendUsable;
  if Length(Data) > FMaxMessageSize then
    raise EArgumentException.Create(
      'TMessageStream.SendMessage: the message is ' + IntToStr(Length(Data)) +
          ' bytes, more than MaxMessageSize (' + IntToStr(FMaxMessageSize) + ')'
    );
  var Frame: TBytes;
  SetLength(Frame, DataHeaderSize + Length(Data));
  var Size := Cardinal(Length(Data));
  Frame[0] := KindData;
  Frame[1] := Byte(Size shr 24);
  Frame[2] := Byte((Size shr 16) and $FF);
  Frame[3] := Byte((Size shr 8) and $FF);
  Frame[4] := Byte(Size and $FF);
  BytesCopy(Frame, DataHeaderSize, Data, 0, Length(Data));
  SendLocked(Frame);
end;

procedure TMessageStream.CloseSend;
begin
  CheckSendUsable;
  Inc(FSenders);
  try
    FSendLock.Acquire;
    try
      CheckSendUsable;
      var Frame: TBytes;
      SetLength(Frame, 1);
      Frame[0] := KindEnd;
      WriteFrame(Frame);
      FEndSent := True;
    finally
      FSendLock.Release;
    end;
  finally
    Dec(FSenders);
  end;
end;

// Makes the buffer hold Count bytes from FInStart. Reading waits for the stream only when
// Wait, and asks it for all the room in the buffer: a read returns what has arrived, so it does
// not wait past the bytes the frame needs. False when the stream ended first (Wait) or the
// bytes have not been read yet (not Wait).
function TMessageStream.Buffered(Count: Integer; Wait: Boolean): Boolean;
begin
  if FInEnd - FInStart >= Count then
    Exit(True);
  if not Wait then
    Exit(False);
  if FInStart + Count > Length(FInput) then
  begin
    // Move the unread bytes to the front of a buffer with room for Count
    var Size := Count;
    if Size < ReadChunkSize then
      Size := ReadChunkSize;
    var Bigger: TBytes;
    SetLength(Bigger, Size);
    BytesCopy(Bigger, 0, FInput, FInStart, FInEnd - FInStart);
    FInput := Bigger;
    FInEnd := FInEnd - FInStart;
    FInStart := 0;
  end;
  while FInEnd - FInStart < Count do
  begin
    var N := FReader.Read(FInput, FInEnd, Length(FInput) - FInEnd);
    if N <= 0 then
      Exit(False);
    Inc(FInEnd, N);
  end;
  Result := True;
end;

// The byte at Offset from FInStart, which Buffered has made sure of.
function TMessageStream.InputByte(Offset: Integer): Byte;
begin
  Result := FInput[FInStart + Offset];
end;

procedure TMessageStream.FailReceive(const Msg: string);
begin
  FReceiveBroken := True;
  raise EMessageStreamError.Create(Msg);
end;

// Checks the greeting and takes it out of the buffer. Each byte of the magic is checked as it
// arrives, so that a peer that writes something else is told apart from a greeting cut short.
// False when not Wait and the whole greeting is not in the buffer yet (nothing is taken out).
// A failure after its first byte marks the receiving side broken.
function TMessageStream.ParseGreeting(Wait: Boolean): Boolean;
begin
  if not Buffered(1, Wait) then
  begin
    if not Wait then
      Exit(False);
    FailReceive('the stream ended before the greeting of the message stream');
  end;
  try
    for var I := 1 to Length(GreetingMagic) do
    begin
      if not Buffered(I, Wait) then
      begin
        if not Wait then
          Exit(False);
        FailReceive('the stream ended in the greeting of the message stream');
      end;
      if InputByte(I - 1) <> Ord(GreetingMagic[I]) then
        FailReceive('the peer is not a Puy message stream');
    end;
    if not Buffered(GreetingSize, Wait) then
    begin
      if not Wait then
        Exit(False);
      FailReceive('the stream ended in the greeting of the message stream');
    end;
  except
    FReceiveBroken := True;
    raise;
  end;
  var Version := (Integer(InputByte(4)) shl 8) or InputByte(5);
  if Version <> ProtocolVersion then
    FailReceive(
      'the peer speaks version ' + IntToStr(Version) + ' of the Puy message stream, not ' +
          IntToStr(ProtocolVersion)
    );
  Inc(FInStart, GreetingSize);
  FGreetingRead := True;
  Result := True;
end;

// Reads one frame from the buffer and takes it out: a message into Data, or Ended for the end
// of messages. False when not Wait and the whole frame is not in the buffer yet (nothing is
// taken out). A failure after the first byte of the frame (the end of the stream, a timeout,
// a cancellation) leaves the stream in the middle of the frame, so it marks the receiving side
// broken; one before it leaves the stream at the boundary.
function TMessageStream.ParseFrame(Wait: Boolean; out Data: TBytes; out Ended: Boolean): Boolean;
begin
  Data := nil;
  Ended := False;
  if not Buffered(1, Wait) then
  begin
    if not Wait then
      Exit(False);
    FailReceive('the stream ended without the end of messages');
  end;
  try
    case InputByte(0) of
      KindEnd:
      begin
        Inc(FInStart);
        FEndReceived := True;
        Ended := True;
        Exit(True);
      end;
      KindData: ;
    else
      FailReceive('unknown frame kind ' + IntToStr(InputByte(0)) + ' in the message stream');
    end;
    if not Buffered(DataHeaderSize, Wait) then
    begin
      if not Wait then
        Exit(False);
      FailReceive('the stream ended in the length of a message');
    end;
    var Size := (Int64(InputByte(1)) shl 24) or (Int64(InputByte(2)) shl 16) or
        (Int64(InputByte(3)) shl 8) or InputByte(4);
    if Size > FMaxMessageSize then
      FailReceive(
        'the peer sent a message of ' + IntToStr(Size) + ' bytes, more than MaxMessageSize (' +
            IntToStr(FMaxMessageSize) + ')'
      );
    if not Buffered(DataHeaderSize + Size, Wait) then
    begin
      if not Wait then
        Exit(False);
      FailReceive('the stream ended in the middle of a message');
    end;
    SetLength(Data, Size);
    BytesCopy(Data, 0, FInput, FInStart + DataHeaderSize, Size);
    Inc(FInStart, DataHeaderSize + Size);
  except
    FReceiveBroken := True;
    Data := nil;
    raise;
  end;
  if FInStart = FInEnd then
  begin
    FInStart := 0;
    FInEnd := 0;
    if Length(FInput) > ReadChunkSize then
      FInput := nil;
  end;
  Result := True;
end;

function TMessageStream.ReceiveLocked(out Data: TBytes): Boolean;
begin
  Data := nil;
  CheckReceiveUsable;
  if FEndReceived then
    Exit(False);
  // The greeting only keeps two sides that both start by receiving from waiting for each other.
  // A peer that sent its messages and closed may have closed its reading side, so a failed
  // write breaks only the sending side (SendGreetingIfNeeded marks it) and the receive goes
  // on. A timeout or a cancellation of the waiting task still ends the receive.
  try
    SendGreetingIfNeeded;
  except
    on E: Exception do
      if (E is ETimeoutError) or (E is ECanceledError) or (E is EInterrupted) then
        raise;
  end;
  if not FGreetingRead then
    ParseGreeting(True);
  var Ended: Boolean;
  ParseFrame(True, Data, Ended);
  Result := not Ended;
end;

function TMessageStream.ReceiveMessage(out Data: TBytes): Boolean;
begin
  Data := nil;
  CheckReceiveUsable;
  Inc(FReceivers);
  try
    FReceiveLock.Acquire;
    try
      Result := ReceiveLocked(Data);
    finally
      FReceiveLock.Release;
    end;
  finally
    Dec(FReceivers);
  end;
end;

// Receives a message only when the buffer holds the whole of it (and the greeting before it),
// with no I/O and no wait. False while another task receives or waits to, and after the end of
// messages. FReceivers counts those tasks; the check and the parse do not switch tasks.
function TMessageStream.TryReceiveMessage(out Data: TBytes): Boolean;
begin
  Data := nil;
  CheckReceiveUsable;
  if FEndReceived or (FReceivers > 0) then
    Exit(False);
  if not FGreetingRead and not ParseGreeting(False) then
    Exit(False);
  var Ended: Boolean;
  if not ParseFrame(False, Data, Ended) then
    Exit(False);
  Result := not Ended;
end;

function TMessageStream.EndReceived: Boolean;
begin
  Result := FEndReceived;
end;

procedure TMessageStream.Close;
begin
  if FClosed then
    Exit;
  // A send in progress or waiting would interleave its frame with the end of messages.
  if not FEndSent and not FSendBroken and (FSenders = 0) then
    try
      CloseSend;
    except
      // Closing still releases the streams when the peer went away.
    end;
  FClosed := True;
  var Reader := FReader;
  var Writer := FWriter;
  if Reader <> nil then
    Reader.Close;
  if (Writer <> nil) and (Writer <> Reader) then
    Writer.Close;
end;

end.
