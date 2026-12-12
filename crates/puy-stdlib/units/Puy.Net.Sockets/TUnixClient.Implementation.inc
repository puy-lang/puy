constructor TUnixClient.Create(const Handle: TUnixHandle);
begin
  inherited Create;
  FHandle := Handle;
end;

class function TUnixClient.Connect(const Path: string; Timeout: Integer): TUnixClient;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TUnixClient.Connect: the timeout must be -1 or more'
    );
  CheckUnixPath(Path, 'TUnixClient.Connect');
  var Handle: TUnixHandle;
  try
    if Timeout = -1 then
      Handle := UnixConnect(Path)
    else
      Handle := TTask.WithTimeout<TUnixHandle>(
        Cardinal(Timeout),
        function: TUnixHandle
        begin
          Result := UnixConnect(Path);
        end
      );
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  Result := TUnixClient.Create(Handle);
end;

function TUnixClient.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count = 0 then
    Exit(0);
  var Part: TBytes;
  try
    Part := FHandle.Read(Count);
  except
    on E: ESocketHandleClosed do
      raise EStreamError.Create(E.Message);
    on E: EInOutError do
      raise SocketError(E);
  end;
  Result := Length(Part);
  if Result > Count then
    raise ESocketError.Create('cannot read from socket: the host returned too many bytes');
  BytesCopy(Buffer, Offset, Part, 0, Result);
end;

function TUnixClient.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FWriteShut then
    raise EStreamError.Create('the write side of the stream is shut down');
  if Count <> 0 then
    try
      FHandle.Write(Buffer, Offset, Count);
    except
      on E: ESocketHandleClosed do
        raise EStreamError.Create(E.Message);
      on E: EInOutError do
        raise SocketError(E);
    end;
  Result := Count;
end;

procedure TUnixClient.ShutdownWrite;
begin
  CheckUsable;
  if FWriteShut then
    Exit;
  try
    FHandle.ShutdownWrite;
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  FWriteShut := True;
end;

procedure TUnixClient.CloseCore;
begin
  if FHandle <> nil then
  begin
    FHandle.Close;
    FHandle := nil;
  end;
end;

function TUnixClient.PollSourceCore: TPollSource;
begin
  Result := FHandle.PollSource;
end;

function TUnixClient.OSHandleCore(Detach: Boolean): TOSHandle;
begin
  if Detach then
    Result := FHandle.DetachOSHandle
  else
    Result := FHandle.OSHandle;
end;
