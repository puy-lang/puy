// puy-test: clock=0
program RpcEndpointEnvelopes;

// The envelopes of TRpcEndpoint written by hand on the other side of the connection: a kind of a
// later version and a response to no call are ignored, an error envelope makes ERemoteError (an
// error kind of a later version is Exception), the request's time limit becomes the handler's
// deadline, a cancel envelope stops the handler and no response goes back, and a message that is
// not an envelope ends Serve without an exception while the call waiting ends with ERemoteError
// (Disconnected).
uses
  System.SysUtils, System.Classes, System.TimeSpan, Puy.Isolates, Puy.IO.Messages, Puy.IO.Rpc,
  Puy.Tasks, Puy.Cbor;

type
  // One direction of the connection is a channel of messages; Close ends it.
  TMemoryConnection = class(TRefObject, IMessageConnection)
  private
    FIn: TChannel<TBytes>;
    FOut: TChannel<TBytes>;
    FName: string;
    FTap: Boolean;
  public
    constructor Create(const Name: string; const AIn, AOut: TChannel<TBytes>);
    procedure SendMessage(const Data: TBytes);
    function ReceiveMessage(out Data: TBytes): Boolean;
    procedure CloseSend;
    procedure Close;
    property Tap: Boolean read FTap write FTap;
  end;

constructor TMemoryConnection.Create(const Name: string; const AIn, AOut: TChannel<TBytes>);
begin
  inherited Create;
  FName := Name;
  FIn := AIn;
  FOut := AOut;
end;

procedure TMemoryConnection.SendMessage(const Data: TBytes);
begin
  if FTap then
  begin
    var Hex := '';
    for var B in Data do
      Hex := Hex + IntToHex(B, 2) + ' ';
    WriteLn('  ', FName, ' sends ', Trim(Hex));
  end;
  FOut.Send(Data);
end;

function TMemoryConnection.ReceiveMessage(out Data: TBytes): Boolean;
begin
  Data := nil;
  try
    Data := FIn.Receive;
    Result := True;
  except
    on E: EChannelClosed do
      Result := False;
  end;
end;

procedure TMemoryConnection.CloseSend;
begin
  FOut.Close;
end;

procedure TMemoryConnection.Close;
begin
  FOut.Close;
  WriteLn('  ', FName, ' closed');
end;

procedure Connect(out A, B: TMemoryConnection);
begin
  var AToB := TChannel<TBytes>.Create(8);
  var BToA := TChannel<TBytes>.Create(8);
  A := TMemoryConnection.Create('client', BToA, AToB);
  B := TMemoryConnection.Create('server', AToB, BToA);
end;

var
  PeerConnection, EndpointConnection: TMemoryConnection;
  Endpoint: TRpcEndpoint;

procedure Send(const Env: TRpcEnvelope);
begin
  PeerConnection.SendMessage(TCbor.Serialize<TRpcEnvelope>(Env));
end;

function Receive: TRpcEnvelope;
begin
  var Data: TBytes;
  if not PeerConnection.ReceiveMessage(Data) then
    raise Exception.Create('the endpoint ended');
  Result := TCbor.Deserialize<TRpcEnvelope>(Data);
  Write('peer receives kind ', Result.Kind, ' id ', Result.Id);
  if Result.Method <> '' then
    Write(' method ', Result.Method);
  if Result.Timeout.HasValue then
    Write(' timeout ', Result.Timeout.Value);
  if Result.Kind = 4 then
    Write(' error ', Result.Error, ' [', Result.RemoteClass, '] ', Result.Message);
  if Result.Kind = 3 then
    Write(' body ', TCbor.Deserialize<string>(Result.Body));
  WriteLn;
end;

function Envelope(Kind: Integer; Id: UInt64): TRpcEnvelope;
begin
  Result := Default(TRpcEnvelope);
  Result.Kind := Kind;
  Result.Id := Id;
end;

begin
  Connect(PeerConnection, EndpointConnection);
  Endpoint := TRpcEndpoint.Create(EndpointConnection);
  Endpoint.Register<Integer, string>('sleep',
    function(Ms: Integer): string
    begin
      var Left: TTimeSpan;
      if TTask.TryGetTimeRemaining(Left) then
        WriteLn('  handler: ', Left.TotalMilliseconds:0:0, ' ms left')
      else
        WriteLn('  handler: no deadline');
      try
        Sleep(Ms);
      except
        on E: Exception do
        begin
          WriteLn('  handler: stopped by ', E.ClassName);
          raise;
        end;
      end;
      Result := 'slept ' + IntToStr(Ms);
    end);
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      var Serving := G.Future(
        procedure
        begin
          Endpoint.Serve;
          WriteLn('Serve returned');
        end);
      var Caller := G.Future(
        procedure
        begin
          try
            WriteLn('call: ', Endpoint.Call<string, string>('remote', 'a'));
            Endpoint.Call<string, string>('remote', 'b');
          except
            on E: ERemoteError do
              WriteLn('call: ERemoteError ', E.Kind, ' [', E.RemoteClassName, '] ', E.Message, ' / ',
                E.RemoteStackTrace);
          end;
          try
            Endpoint.Call<string, string>('remote', 'c');
          except
            on E: ERemoteError do
              WriteLn('call: ERemoteError ', E.Kind, ' ', E.Message);
          end;
          try
            Endpoint.Call<string, string>('remote', 'd');
          except
            on E: ERemoteError do
              WriteLn('call: ERemoteError ', E.Kind, ' ', E.Message);
          end;
        end);

      // A response to the first call, after envelopes the endpoint ignores
      var Request := Receive;
      Send(Envelope(99, Request.Id));
      var Stray := Envelope(3, Request.Id + 100);
      Stray.Body := TCbor.Serialize<string>('stray');
      Send(Stray);
      var Answer := Envelope(3, Request.Id);
      Answer.Body := TCbor.Serialize<string>('answer');
      Send(Answer);

      // An error to the second
      Request := Receive;
      var Failure := Envelope(4, Request.Id);
      Failure.RemoteClass := 'EPeerError';
      Failure.Message := 'it went wrong';
      Failure.Trace := 'at Peer.Work';
      Send(Failure);

      // An error of a kind of a later version is an Exception
      Request := Receive;
      Failure := Envelope(4, Request.Id);
      Failure.Error := 'Overloaded';
      Failure.Message := 'try later';
      Send(Failure);

      // A request with a time limit, and one canceled
      var Call := Envelope(1, 7);
      Call.Method := 'sleep';
      Call.Body := TCbor.Serialize<Integer>(10);
      Call.Timeout := 250;
      Send(Call);
      Receive;
      Receive;
      Call.Id := 8;
      Call.Body := TCbor.Serialize<Integer>(1000);
      Call.Timeout.Clear;
      Send(Call);
      Sleep(5);
      Send(Envelope(5, 8));
      Sleep(5);
      Call.Id := 9;
      Call.Method := 'missing';
      Send(Call);
      Receive;

      // Not an envelope: the endpoint stops
      PeerConnection.SendMessage([$01, $02]);
      Serving.Wait;
      Caller.Wait;
    end);
  WriteLn('done');
end.
