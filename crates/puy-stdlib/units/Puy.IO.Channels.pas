unit Puy.IO.Channels;

// TRemoteChannel<T>: a channel of typed values over a message connection (Puy.IO.Messages),
// with the same operations as TChannel<T> through ISender<T> and IReceiver<T> (Puy.Isolates).
// The values travel as CBOR (Puy.Cbor). See docs/spec/stdlib/Puy.IO.Channels/README.md.

interface

uses
  Puy.Cbor,
  Puy.IO.Messages,
  Puy.Isolates,
  System.Classes,
  System.SysUtils;

type
  TRemoteChannel<T> = class(TRefObject, ISender<T>, IReceiver<T>)
  private
    FConnection: IMessageConnection;
    // The connection as one that hands out a message it has already read (nil when it cannot)
    FBuffered: IBufferedMessageConnection;
    FSendClosed: Boolean;
    FReceiveEnded: Boolean;
    FConnectionClosed: Boolean;
    procedure Setup(const Connection: IMessageConnection);
    procedure CloseWhenDone;
    function Decode(const Data: TBytes): T;
  public
    constructor Create(const Connection: IMessageConnection); overload;
    constructor Create(const Stream: TStream); overload;
    constructor Create(const ReadStream, WriteStream: TStream); overload;
    procedure Send(const Value: T);
    function Receive: T;
    function TryReceive(out Value: T): Boolean;
    procedure Close;
    function GetEnumerator: TReceiverEnumerator<T>;
    property Connection: IMessageConnection read FConnection;
  end;

implementation

const
  ClosedChannel = 'the channel is closed';

{ TRemoteChannel<T> }

constructor TRemoteChannel<T>.Create(const Connection: IMessageConnection);
begin
  inherited Create;
  Setup(Connection);
end;

constructor TRemoteChannel<T>.Create(const Stream: TStream);
begin
  inherited Create;
  if Stream = nil then
    raise EArgumentNilException.Create('TRemoteChannel.Create: the stream is nil');
  Setup(TMessageStream.Create(Stream));
end;

constructor TRemoteChannel<T>.Create(const ReadStream, WriteStream: TStream);
begin
  inherited Create;
  if (ReadStream = nil) or (WriteStream = nil) then
    raise EArgumentNilException.Create('TRemoteChannel.Create: the stream is nil');
  Setup(TMessageStream.Create(ReadStream, WriteStream));
end;

procedure TRemoteChannel<T>.Setup(const Connection: IMessageConnection);
begin
  if Connection = nil then
    raise EArgumentNilException.Create('TRemoteChannel.Create: the connection is nil');
  FConnection := Connection;
  if not Supports(Connection, IBufferedMessageConnection, FBuffered) then
    FBuffered := nil;
end;

// Closes the connection once this side sent the end and received the peer's.
procedure TRemoteChannel<T>.CloseWhenDone;
begin
  if FSendClosed and FReceiveEnded and not FConnectionClosed then
  begin
    FConnectionClosed := True;
    FConnection.Close;
  end;
end;

// A message that does not make a T raises ESerializationError; the message is read, so the
// channel goes on with the next one.
function TRemoteChannel<T>.Decode(const Data: TBytes): T;
begin
  Result := TCbor.Deserialize<T>(Data);
end;

procedure TRemoteChannel<T>.Send(const Value: T);
begin
  if FSendClosed then
    raise EChannelClosed.Create(ClosedChannel);
  FConnection.SendMessage(TCbor.Serialize<T>(Value));
end;

function TRemoteChannel<T>.Receive: T;
begin
  var Data: TBytes;
  if FReceiveEnded or not FConnection.ReceiveMessage(Data) then
  begin
    FReceiveEnded := True;
    CloseWhenDone;
    raise EChannelClosed.Create(ClosedChannel);
  end;
  Result := Decode(Data);
end;

function TRemoteChannel<T>.TryReceive(out Value: T): Boolean;
begin
  Value := Default(T);
  if FReceiveEnded or (FBuffered = nil) then
    Exit(False);
  var Data: TBytes;
  if not FBuffered.TryReceiveMessage(Data) then
  begin
    // The end of messages may have been in the buffer
    if FBuffered.EndReceived then
    begin
      FReceiveEnded := True;
      CloseWhenDone;
    end;
    Exit(False);
  end;
  Value := Decode(Data);
  Result := True;
end;

procedure TRemoteChannel<T>.Close;
begin
  if FSendClosed then
    Exit;
  FSendClosed := True;
  // The connection closes only after this side closed (CloseWhenDone), so it is open here.
  try
    FConnection.CloseSend;
  except
    // After the peer's end it reads no more, so a failed write loses nothing (as
    // TMessageStream.Close does): the peer may already have closed the connection.
    if not FReceiveEnded then
      raise;
  end;
  CloseWhenDone;
end;

function TRemoteChannel<T>.GetEnumerator: TReceiverEnumerator<T>;
begin
  Result := TReceiverEnumerator<T>.Create(Self);
end;

end.
