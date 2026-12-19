constructor TTcpListener.Create(const Handle: TTcpListenerHandle);
begin
  inherited Create;
  FHandle := Handle;
end;

class function TTcpListener.Listen(Port: Word; Backlog: Integer): TTcpListener;
begin
  Result := Listen(TIPEndPoint.Create(TIPAddress.IPv6Any, Port), Backlog);
end;

class function TTcpListener.Listen(const EndPoint: TIPEndPoint; Backlog: Integer): TTcpListener;
begin
  if Backlog < 1 then
    raise EArgumentOutOfRangeException.Create('TTcpListener.Listen: the backlog must be 1 or more');
  var Handle: TTcpListenerHandle;
  try
    Handle := TcpListen(EndPoint.Address.GetBytes, EndPoint.Port, Backlog);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  Result := TTcpListener.Create(Handle);
end;

// The listeners the parent process passed (TCommand.PassListener), once
// (docs/spec/stdlib/Puy.Net.Sockets/README.md 5.7).
class function TTcpListener.PassedListeners: TArray<TTcpListener>;
begin
  var Passed: TPassedListeners;
  try
    Passed := TakePassedTcpListeners;
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  SetLength(Result, Passed.Count);
  for var I := 0 to High(Result) do
    Result[I] := TTcpListener.Create(Passed.Take(I));
end;

procedure TTcpListener.CheckOpen;
begin
  if FHandle = nil then
    raise EInOutError.Create('the listener is closed');
end;

function TTcpListener.Accept(Timeout: Integer): TTcpClient;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TTcpListener.Accept: the timeout must be -1 or more'
    );
  CheckOpen;
  var Handle := FHandle;
  var Accepted: TTcpHandle;
  try
    if Timeout = -1 then
      Accepted := Handle.Accept
    else
      Accepted := TTask.WithTimeout<TTcpHandle>(
        Cardinal(Timeout),
        function: TTcpHandle
        begin
          Result := Handle.Accept;
        end
      );
  except
    on E: ESocketHandleClosed do
      raise EInOutError.Create(E.Message);
    on E: EInOutError do
      raise SocketError(E);
  end;
  Result := TTcpClient.Create(Accepted);
end;

function TTcpListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  Result := Accept(Timeout);
end;

function TTcpListener.Address: string;
begin
  CheckOpen;
  Result := 'tcp://' + LocalEndPoint.ToString;
end;

procedure TTcpListener.Close;
begin
  if FHandle <> nil then
  begin
    FHandle.Close;
    FHandle := nil;
  end;
end;

function TTcpListener.PollSource: TPollSource;
begin
  CheckOpen;
  Result := FHandle.PollSource;
end;

function TTcpListener.PollPending(Events: TPollEvents): TPollEvents;
begin
  CheckOpen;
  Result := [];
end;

function TTcpListener.OSHandle: TOSHandle;
begin
  CheckOpen;
  Result := FHandle.OSHandle;
end;

function TTcpListener.DetachOSHandle: TOSHandle;
begin
  CheckOpen;
  Result := FHandle.DetachOSHandle;
  Close;
end;

function TTcpListener.GetLocalEndPoint: TIPEndPoint;
begin
  CheckOpen;
  try
    Result := ToEndPoint(FHandle.LocalEndPoint);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;
