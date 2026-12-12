constructor TNamedPipeClient.Create(const Handle: TPipeHandle);
begin
  inherited Create;
  FHandle := Handle;
end;

function TNamedPipeClient.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := ReadHandle(FHandle, Buffer, Offset, Count);
end;

function TNamedPipeClient.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := WriteHandle(FHandle, Buffer, Offset, Count);
end;

procedure TNamedPipeClient.CloseCore;
begin
  CloseHandle(FHandle);
end;

function TNamedPipeClient.PollSourceCore: TPollSource;
begin
  Result := FHandle.PollSource;
end;

function TNamedPipeClient.OSHandleCore(Detach: Boolean): TOSHandle;
begin
  if Detach then
    Result := FHandle.DetachOSHandle
  else
    Result := FHandle.OSHandle;
end;

// Connects to the pipe, trying again while all of its instances are busy.
function ConnectNamedPipe(const Path, Name: string): TPipeHandle;
begin
  var Delay := RetryFirstDelay;
  Result := TryConnectNamedPipe(Path, Name);
  while Result = nil do
  begin
    Sleep(Delay);
    Delay := NextRetryDelay(Delay);
    Result := TryConnectNamedPipe(Path, Name);
  end;
end;

class function TNamedPipe.Connect(const Name: string; Timeout: Integer): TNamedPipeClient;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TNamedPipe.Connect: the timeout must be -1 or more');
  var Path := NamedPipePath(Name, 'TNamedPipe.Connect');
  var Handle: TPipeHandle;
  if Timeout = -1 then
    Handle := ConnectNamedPipe(Path, Name)
  else
    Handle := TTask.WithTimeout<TPipeHandle>(
      Cardinal(Timeout),
      function: TPipeHandle
      begin
        Result := ConnectNamedPipe(Path, Name);
      end
    );
  Result := TNamedPipeClient.Create(Handle);
end;

constructor TNamedPipeListener.Create(const Handle: TNamedPipeListenerHandle; const Path: string);
begin
  inherited Create;
  FHandle := Handle;
  FPath := Path;
end;

class function TNamedPipeListener.Listen(const Name: string): TNamedPipeListener;
begin
  var Path := NamedPipePath(Name, 'TNamedPipeListener.Listen');
  Result := TNamedPipeListener.Create(ListenNamedPipe(Path, Name), Path);
end;

procedure TNamedPipeListener.CheckOpen;
begin
  if FHandle = nil then
    raise EInOutError.Create('the listener is closed');
end;

function TNamedPipeListener.Accept(Timeout: Integer): TNamedPipeClient;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TNamedPipeListener.Accept: the timeout must be -1 or more'
    );
  CheckOpen;
  var Handle := FHandle;
  var Accepted: TPipeHandle;
  try
    if Timeout = -1 then
      Accepted := Handle.Accept
    else
      Accepted := TTask.WithTimeout<TPipeHandle>(
        Cardinal(Timeout),
        function: TPipeHandle
        begin
          Result := Handle.Accept;
        end
      );
  except
    on E: EPipeHandleClosed do
      raise EInOutError.Create(E.Message);
  end;
  Result := TNamedPipeClient.Create(Accepted);
end;

procedure TNamedPipeListener.Close;
begin
  if FHandle <> nil then
  begin
    FHandle.Close;
    FHandle := nil;
  end;
end;

function TNamedPipeListener.GetPath: string;
begin
  CheckOpen;
  Result := FPath;
end;

function TNamedPipeListener.PollSource: TPollSource;
begin
  CheckOpen;
  Result := FHandle.PollSource;
end;

function TNamedPipeListener.PollPending(Events: TPollEvents): TPollEvents;
begin
  CheckOpen;
  Result := [];
end;

function TNamedPipeListener.OSHandle: TOSHandle;
begin
  CheckOpen;
  Result := FHandle.OSHandle;
end;

function TNamedPipeListener.DetachOSHandle: TOSHandle;
begin
  CheckOpen;
  Result := FHandle.DetachOSHandle;
  Close;
end;
