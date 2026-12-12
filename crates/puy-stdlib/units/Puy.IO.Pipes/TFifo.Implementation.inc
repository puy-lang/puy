class procedure TFifo.Create(const Path: string);
begin
  CheckFifoPath(Path, 'TFifo.Create');
  CreateFifo(Path);
end;

class function TFifo.OpenReader(const Path: string; Timeout: Integer): TPipeReader;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TFifo.OpenReader: the timeout must be -1 or more');
  CheckFifoPath(Path, 'TFifo.OpenReader');
  var Handle: TPipeHandle;
  if Timeout = -1 then
    Handle := OpenFifoReader(Path)
  else
    Handle := TTask.WithTimeout<TPipeHandle>(
      Cardinal(Timeout),
      function: TPipeHandle
      begin
        Result := OpenFifoReader(Path);
      end
    );
  Result := TPipeReader.Create(Handle);
end;

// Opens the writing end, trying again until a reader has the FIFO open.
function OpenFifoWriter(const Path: string): TPipeHandle;
begin
  var Delay := RetryFirstDelay;
  Result := TryOpenFifoWriter(Path);
  while Result = nil do
  begin
    Sleep(Delay);
    Delay := NextRetryDelay(Delay);
    Result := TryOpenFifoWriter(Path);
  end;
end;

class function TFifo.OpenWriter(const Path: string; Timeout: Integer): TPipeWriter;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TFifo.OpenWriter: the timeout must be -1 or more');
  CheckFifoPath(Path, 'TFifo.OpenWriter');
  var Handle: TPipeHandle;
  if Timeout = -1 then
    Handle := OpenFifoWriter(Path)
  else
    Handle := TTask.WithTimeout<TPipeHandle>(
      Cardinal(Timeout),
      function: TPipeHandle
      begin
        Result := OpenFifoWriter(Path);
      end
    );
  Result := TPipeWriter.Create(Handle);
end;
