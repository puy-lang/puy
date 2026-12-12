function ToEndPoint(const Native: TNativeEndPoint): TIPEndPoint;
begin
  Result := TIPEndPoint.Create(TIPAddress.FromBytes(Native.Address), Word(Native.Port));
end;

const
  // The numbers of the options for TTcpHandle.Option and SetOption.
  OptionNoDelay = 0;
  OptionKeepAlive = 1;
  OptionSendBufferSize = 2;
  OptionReceiveBufferSize = 3;
  // The longest keep-alive time every OS accepts (Linux's limit).
  MaxKeepAlive = 32767;
  // How long an attempt of Connect(Host, ...) goes unanswered before the next one starts
  // (RFC 8305's Connection Attempt Delay).
  ConnectAttemptDelay = 250;

type
  // The end of one attempt of Connect(Host, ...): the handle, or the failure.
  TConnectAttempt = record
    Handle: TTcpHandle;
    Error: ESocketError;
  end;

// The addresses with the two families alternating, starting with the family of the first
// (RFC 8305, section 4); each family keeps the resolver's order.
function InterleaveFamilies(const Addresses: TArray<TIPAddress>): TArray<TIPAddress>;
begin
  var Same: TArray<TIPAddress>;
  var Other: TArray<TIPAddress>;
  SetLength(Same, Length(Addresses));
  SetLength(Other, Length(Addresses));
  var SameCount := 0;
  var OtherCount := 0;
  for var Address in Addresses do
    if Address.Family = Addresses[0].Family then
    begin
      Same[SameCount] := Address;
      Inc(SameCount);
    end
    else
    begin
      Other[OtherCount] := Address;
      Inc(OtherCount);
    end;
  SetLength(Result, Length(Addresses));
  var Count := 0;
  for var I := 0 to High(Addresses) do
  begin
    if I < SameCount then
    begin
      Result[Count] := Same[I];
      Inc(Count);
    end;
    if I < OtherCount then
    begin
      Result[Count] := Other[I];
      Inc(Count);
    end;
  end;
end;

function AttemptConnect(const Address: TIPAddress; Port: Integer): TConnectAttempt;
begin
  Result := Default(TConnectAttempt);
  try
    Result.Handle := TcpConnect(Address.GetBytes, Port);
  except
    on E: EInOutError do
      Result.Error := SocketError(E);
  end;
end;

function StartAttempt(G: TTaskGroup; const Address: TIPAddress; Port: Integer): IFuture<
  TConnectAttempt
>;
begin
  Result := G.Future<TConnectAttempt>(
    function: TConnectAttempt
    begin
      Result := AttemptConnect(Address, Port);
    end
  );
end;

// Happy Eyeballs (docs/design/net.md 4.2): an attempt starts when the one before it fails or
// goes unanswered for ConnectAttemptDelay; the first to connect wins and the rest are canceled.
// When all fail, the failure of the first attempt is raised with the number of addresses.
function ConnectAny(const Addresses: TArray<TIPAddress>; Port: Integer): TTcpHandle;
begin
  Result := TTask.Group<TTcpHandle>(
    function(G: TTaskGroup): TTcpHandle
    begin
      Result := nil;
      var Count := Length(Addresses);
      var Attempts: TArray<IFuture<TConnectAttempt>>;
      var Errors: TArray<ESocketError>;
      SetLength(Attempts, Count);
      SetLength(Errors, Count);
      var Started := 1;
      var Failed := 0;
      Attempts[0] := StartAttempt(G, Addresses[0], Port);
      while True do
      begin
        // The pending attempts, then the delay while an address is left.
        var Cases: TArray<ISelectCase>;
        var Pending: TArray<Integer>;
        SetLength(Cases, Started + 1);
        SetLength(Pending, Started);
        var PendingCount := 0;
        for var I := 0 to Started - 1 do
          if Errors[I] = nil then
          begin
            Cases[PendingCount] := Attempts[I];
            Pending[PendingCount] := I;
            Inc(PendingCount);
          end;
        if Started < Count then
        begin
          Cases[PendingCount] := TTask.After(ConnectAttemptDelay);
          SetLength(Cases, PendingCount + 1);
        end
        else
          SetLength(Cases, PendingCount);
        SetLength(Pending, PendingCount);
        var Chosen := TTask.Select(Cases);
        if Chosen < PendingCount then
        begin
          var I := Pending[Chosen];
          var Attempt := Attempts[I].Value;
          if Attempt.Handle <> nil then
          begin
            for var J in Pending do
              if J <> I then
                Attempts[J].Cancel;
            Exit(Attempt.Handle);
          end;
          Errors[I] := Attempt.Error;
          Inc(Failed);
          if Failed = Count then
          begin
            var E := ESocketError.Create(
              Format('%s (tried %d addresses)', [Errors[0].Message, Count])
            );
            E.ErrorKind := Errors[0].ErrorKind;
            E.ErrorCode := Errors[0].ErrorCode;
            raise E;
          end;
          if Started = Count then
            Continue;
        end;
        Attempts[Started] := StartAttempt(G, Addresses[Started], Port);
        Inc(Started);
      end;
    end
  );
end;

// Resolves the host and connects to one of its addresses.
function ConnectHost(const Host: string; Port: Integer): TTcpHandle;
begin
  var Addresses := InterleaveFamilies(TDns.Resolve(Host));
  if Length(Addresses) = 1 then
    try
      Result := TcpConnect(Addresses[0].GetBytes, Port);
    except
      on E: EInOutError do
        raise SocketError(E);
    end
  else
    Result := ConnectAny(Addresses, Port);
end;

constructor TTcpClient.Create(const Handle: TTcpHandle);
begin
  inherited Create;
  FHandle := Handle;
end;

class function TTcpClient.Connect(const Host: string; Port: Word; Timeout: Integer): TTcpClient;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TTcpClient.Connect: the timeout must be -1 or more');
  if Host = '' then
    raise EArgumentException.Create('TTcpClient.Connect: the host name is empty');
  var PortNumber: Integer := Port;
  var Handle: TTcpHandle;
  if Timeout = -1 then
    Handle := ConnectHost(Host, PortNumber)
  else
    Handle := TTask.WithTimeout<TTcpHandle>(
      Cardinal(Timeout),
      function: TTcpHandle
      begin
        Result := ConnectHost(Host, PortNumber);
      end
    );
  Result := TTcpClient.Create(Handle);
end;

class function TTcpClient.Connect(const EndPoint: TIPEndPoint; Timeout: Integer): TTcpClient;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TTcpClient.Connect: the timeout must be -1 or more');
  var Address := EndPoint.Address.GetBytes;
  var Port: Integer := EndPoint.Port;
  var Handle: TTcpHandle;
  try
    if Timeout = -1 then
      Handle := TcpConnect(Address, Port)
    else
      Handle := TTask.WithTimeout<TTcpHandle>(
        Cardinal(Timeout),
        function: TTcpHandle
        begin
          Result := TcpConnect(Address, Port);
        end
      );
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  Result := TTcpClient.Create(Handle);
end;

function TTcpClient.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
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

function TTcpClient.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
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

procedure TTcpClient.ShutdownWrite;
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

function TTcpClient.GetLocalEndPoint: TIPEndPoint;
begin
  CheckUsable;
  try
    Result := ToEndPoint(FHandle.LocalEndPoint);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

function TTcpClient.GetRemoteEndPoint: TIPEndPoint;
begin
  CheckUsable;
  try
    Result := ToEndPoint(FHandle.RemoteEndPoint);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

function TTcpClient.GetOption(Which: Integer): Integer;
begin
  CheckUsable;
  try
    Result := FHandle.Option(Which);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

procedure TTcpClient.SetOption(Which, Value: Integer);
begin
  CheckUsable;
  try
    FHandle.SetOption(Which, Value);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

function TTcpClient.GetNoDelay: Boolean;
begin
  Result := GetOption(OptionNoDelay) <> 0;
end;

procedure TTcpClient.SetNoDelay(Value: Boolean);
begin
  SetOption(OptionNoDelay, Ord(Value));
end;

function TTcpClient.GetKeepAlive: Integer;
begin
  Result := GetOption(OptionKeepAlive);
end;

procedure TTcpClient.SetKeepAlive(Value: Integer);
begin
  if (Value <> -1) and ((Value < 1) or (Value > MaxKeepAlive)) then
    raise EArgumentOutOfRangeException.Create(
      'TTcpClient.KeepAlive: the time must be -1 or from 1 to 32767 seconds'
    );
  SetOption(OptionKeepAlive, Value);
end;

function TTcpClient.GetSendBufferSize: Integer;
begin
  Result := GetOption(OptionSendBufferSize);
end;

procedure TTcpClient.SetSendBufferSize(Value: Integer);
begin
  if Value < 1 then
    raise EArgumentOutOfRangeException.Create(
      'TTcpClient.SendBufferSize: the size must be 1 or more'
    );
  SetOption(OptionSendBufferSize, Value);
end;

function TTcpClient.GetReceiveBufferSize: Integer;
begin
  Result := GetOption(OptionReceiveBufferSize);
end;

procedure TTcpClient.SetReceiveBufferSize(Value: Integer);
begin
  if Value < 1 then
    raise EArgumentOutOfRangeException.Create(
      'TTcpClient.ReceiveBufferSize: the size must be 1 or more'
    );
  SetOption(OptionReceiveBufferSize, Value);
end;

procedure TTcpClient.CloseCore;
begin
  if FHandle <> nil then
  begin
    FHandle.Close;
    FHandle := nil;
  end;
end;

function TTcpClient.PollSourceCore: TPollSource;
begin
  Result := FHandle.PollSource;
end;

function TTcpClient.OSHandleCore(Detach: Boolean): TOSHandle;
begin
  if Detach then
    Result := FHandle.DetachOSHandle
  else
    Result := FHandle.OSHandle;
end;
