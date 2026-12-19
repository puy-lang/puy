program RemoteChannelCloseAfterEnd;

// TRemoteChannel<T>.Close after the peer sent its end and closed the connection
// (docs/spec/stdlib/Puy.IO.Channels/README.md 5): writing this side's end fails, the failure
// is dropped and the connection closes. Before the peer's end, the same failure is raised.
uses
  System.SysUtils, System.Classes, Puy.Isolates, Puy.IO.Messages, Puy.IO.Channels, Puy.Cbor;

type
  // The writing end of a connection whose peer may have gone: writes fail once Gone is set.
  TPeerStream = class(TMemoryStream)
  public
    Name: string;
    Gone: Boolean;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure Close; override;
  end;

function TPeerStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Gone then
    raise EInOutError.Create('cannot write: the peer closed the connection');
  Result := inherited Write(Buffer, Offset, Count);
end;

procedure TPeerStream.Close;
begin
  if Name <> '' then
    WriteLn(Name, ' closed');
end;

function Stream(const Name: string): TPeerStream;
begin
  Result := TPeerStream.Create;
  Result.Name := Name;
end;

// What the peer wrote before it closed: the numbers, then the end of messages unless Open.
function PeerBytes(const Name: string; const Numbers: array of Integer; Open: Boolean): TPeerStream;
begin
  // Unnamed while the peer writes, so that releasing the peer's side prints nothing.
  Result := Stream('');
  var Peer: IMessageConnection := TMessageStream.Create(Stream(''), Result);
  for var N in Numbers do
    Peer.SendMessage(TCbor.Serialize<Integer>(N));
  if not Open then
    Peer.CloseSend;
  Peer := nil;
  Result.Position := 0;
  Result.Name := Name;
end;

begin
  // As a counter answering a sender: receive to the end, send the sum, and the sender goes
  // away before this side closes.
  var Output := Stream('output');
  var Counter := TRemoteChannel<Integer>.Create(PeerBytes('input', [1, 2, 3, 4], False), Output);
  var Sum := 0;
  for var N in Counter do
    Inc(Sum, N);
  Counter.Send(Sum);
  Output.Gone := True;
  Counter.Close;
  WriteLn('counter: sum ', Sum, ', closed without an error');

  // The end taken from the buffer by TryReceive counts too. Here the greeting written by the
  // first receive failed already, so the end of messages is not even tried.
  var Output2 := Stream('output 2');
  Output2.Gone := True;
  var Polling := TRemoteChannel<Integer>.Create(PeerBytes('input 2', [5], False), Output2);
  WriteLn('polling: ', Polling.Receive);
  var Value := 0;
  WriteLn('polling: more ', Polling.TryReceive(Value), ' ', Value);
  Polling.Close;
  WriteLn('polling: closed without an error');

  // Receive until EChannelClosed, then the same as the counter.
  var Output4 := Stream('output 4');
  var Direct := TRemoteChannel<Integer>.Create(PeerBytes('input 4', [7], False), Output4);
  Direct.Send(0);
  WriteLn('direct: ', Direct.Receive);
  try
    Direct.Receive;
  except
    on E: EChannelClosed do WriteLn('direct: ', E.Message);
  end;
  Output4.Gone := True;
  Direct.Close;
  WriteLn('direct: closed without an error');

  // Before the peer's end the failure is raised: the peer may still be reading.
  var Output3 := Stream('output 3');
  var Early := TRemoteChannel<Integer>.Create(PeerBytes('input 3', [6], True), Output3);
  Early.Send(0);
  WriteLn('early: ', Early.Receive);
  Output3.Gone := True;
  try
    Early.Close;
  except
    on E: EInOutError do WriteLn('early: ', E.ClassName, ': ', E.Message);
  end;
end.
