constructor TUnixListener.Create(const Handle: TUnixListenerHandle; const Path: string);
begin
  inherited Create;
  FHandle := Handle;
  FPath := Path;
end;

class function TUnixListener.Listen(const Path: string; Backlog: Integer): TUnixListener;
begin
  CheckUnixPath(Path, 'TUnixListener.Listen');
  if Backlog < 1 then
    raise EArgumentOutOfRangeException.Create(
      'TUnixListener.Listen: the backlog must be 1 or more'
    );
  var Handle: TUnixListenerHandle;
  try
    Handle := UnixListen(Path, Backlog);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  Result := TUnixListener.Create(Handle, Path);
end;

procedure TUnixListener.CheckOpen;
begin
  if FHandle = nil then
    raise EInOutError.Create('the listener is closed');
end;

function TUnixListener.Accept(Timeout: Integer): TUnixClient;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TUnixListener.Accept: the timeout must be -1 or more'
    );
  CheckOpen;
  var Handle := FHandle;
  var Accepted: TUnixHandle;
  try
    if Timeout = -1 then
      Accepted := Handle.Accept
    else
      Accepted := TTask.WithTimeout<TUnixHandle>(
        Cardinal(Timeout),
        function: TUnixHandle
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
  Result := TUnixClient.Create(Accepted);
end;

function TUnixListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  Result := Accept(Timeout);
end;

function TUnixListener.Address: string;
begin
  CheckOpen;
  Result := 'unix:' + FPath;
end;

procedure TUnixListener.Close;
begin
  if FHandle <> nil then
  begin
    FHandle.Close;
    FHandle := nil;
  end;
end;

function TUnixListener.PollSource: TPollSource;
begin
  CheckOpen;
  Result := FHandle.PollSource;
end;

function TUnixListener.PollPending(Events: TPollEvents): TPollEvents;
begin
  CheckOpen;
  Result := [];
end;

function TUnixListener.OSHandle: TOSHandle;
begin
  CheckOpen;
  Result := FHandle.OSHandle;
end;

function TUnixListener.DetachOSHandle: TOSHandle;
begin
  CheckOpen;
  Result := FHandle.DetachOSHandle;
  Close;
end;

function TUnixListener.GetPath: string;
begin
  CheckOpen;
  Result := FPath;
end;
