const
  // The numbers of the options for TUdpHandle.Option and SetOption.
  OptionBroadcast = 4;
  OptionTtl = 5;
  OptionMulticastTtl = 6;
  OptionMulticastLoopback = 7;

// Whether the address is a multicast group: 224.0.0.0/4 or ff00::/8.
function IsMulticastAddress(const Address: TIPAddress): Boolean;
begin
  var Bytes := Address.GetBytes;
  if Address.Family = TAddressFamily.IPv4 then
    Result := (Bytes[0] and $F0) = $E0
  else
    Result := Bytes[0] = $FF;
end;

function FamilyName(Family: TAddressFamily): string;
begin
  if Family = TAddressFamily.IPv4 then
    Result := 'IPv4'
  else
    Result := 'IPv6';
end;

constructor TUdpSocket.Create(const Handle: TUdpHandle);
begin
  inherited Create;
  FHandle := Handle;
  FReadTimeout := -1;
  FWriteTimeout := -1;
end;

class function TUdpSocket.Bind(const EndPoint: TIPEndPoint): TUdpSocket;
begin
  var Handle: TUdpHandle;
  try
    Handle := UdpBind(EndPoint.Address.GetBytes, EndPoint.Port);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  Result := TUdpSocket.Create(Handle);
end;

class function TUdpSocket.Bind(Port: Word; Family: TAddressFamily): TUdpSocket;
begin
  if Family = TAddressFamily.IPv4 then
    Result := Bind(TIPEndPoint.Create(TIPAddress.Any, Port))
  else
    Result := Bind(TIPEndPoint.Create(TIPAddress.IPv6Any, Port));
end;

procedure TUdpSocket.CheckOpen;
begin
  if FHandle = nil then
    raise EInOutError.Create('the socket is closed');
end;

procedure TUdpSocket.CheckConnected;
begin
  if not FConnected then
  begin
    var E := EInOutError.Create('the socket is not connected');
    E.ErrorKind := TIOErrorKind.ekNotConnected;
    raise E;
  end;
end;

procedure TUdpSocket.Connect(const EndPoint: TIPEndPoint);
begin
  CheckOpen;
  try
    FHandle.Connect(EndPoint.Address.GetBytes, EndPoint.Port);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  FConnected := True;
end;

procedure TUdpSocket.SendDatagram(const Data: TBytes; const EndPoint: TIPEndPoint; ToPeer: Boolean);
begin
  var Handle := FHandle;
  var Address := EndPoint.Address.GetBytes;
  var Port: Integer := EndPoint.Port;
  try
    if FWriteTimeout = -1 then
    begin
      if ToPeer then
        Handle.Send(Data)
      else
        Handle.SendTo(Data, Address, Port);
    end
    else
      TTask.WithTimeout<Boolean>(
        Cardinal(FWriteTimeout),
        function: Boolean
        begin
          if ToPeer then
            Handle.Send(Data)
          else
            Handle.SendTo(Data, Address, Port);
          Result := True;
        end
      );
  except
    on E: ESocketHandleClosed do
      raise EInOutError.Create(E.Message);
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

procedure TUdpSocket.SendTo(const Data: TBytes; const EndPoint: TIPEndPoint);
begin
  CheckOpen;
  if FConnected then
    raise EInOutError.Create('the socket is connected; use Send');
  SendDatagram(Data, EndPoint, False);
end;

procedure TUdpSocket.Send(const Data: TBytes);
begin
  CheckOpen;
  CheckConnected;
  SendDatagram(Data, Default(TIPEndPoint), True);
end;

function TUdpSocket.ReceiveDatagram(MaxSize: Integer; const Caller: string): TNativeDatagram;
begin
  if MaxSize < 1 then
    raise EArgumentOutOfRangeException.Create(Caller + ': the size must be 1 or more');
  CheckOpen;
  var Handle := FHandle;
  try
    if FReadTimeout = -1 then
      Result := Handle.ReceiveFrom(MaxSize)
    else
      Result := TTask.WithTimeout<TNativeDatagram>(
        Cardinal(FReadTimeout),
        function: TNativeDatagram
        begin
          Result := Handle.ReceiveFrom(MaxSize);
        end
      );
  except
    on E: ESocketHandleClosed do
      raise EInOutError.Create(E.Message);
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

function TUdpSocket.ReceiveFrom(out From: TIPEndPoint; MaxSize: Integer): TBytes;
begin
  var Datagram := ReceiveDatagram(MaxSize, 'TUdpSocket.ReceiveFrom');
  From := TIPEndPoint.Create(TIPAddress.FromBytes(Datagram.Address), Word(Datagram.Port));
  Result := Datagram.Data;
end;

function TUdpSocket.Receive(MaxSize: Integer): TBytes;
begin
  if MaxSize < 1 then
    raise EArgumentOutOfRangeException.Create('TUdpSocket.Receive: the size must be 1 or more');
  CheckOpen;
  CheckConnected;
  Result := ReceiveDatagram(MaxSize, 'TUdpSocket.Receive').Data;
end;

procedure TUdpSocket.ChangeGroup(
  const Group: TIPAddress;
  InterfaceIndex: Integer;
  Join: Boolean;
  const Caller: string
);
begin
  if InterfaceIndex < 0 then
    raise EArgumentOutOfRangeException.Create(Caller + ': the interface index must be 0 or more');
  if not IsMulticastAddress(Group) then
    raise EArgumentException.Create(
      Format(
        '%s: %s is not a multicast address',
        [Caller, Group.ToString]
      )
    );
  CheckOpen;
  var Family := GetLocalEndPoint.Address.Family;
  if Group.Family <> Family then
    raise EArgumentException.Create(
      Format(
        '%s: an %s group needs an %s socket',
        [Caller, FamilyName(Group.Family), FamilyName(Group.Family)]
      )
    );
  try
    FHandle.ChangeGroup(Group.GetBytes, InterfaceIndex, Join);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

procedure TUdpSocket.JoinMulticastGroup(const Group: TIPAddress; InterfaceIndex: Integer);
begin
  ChangeGroup(Group, InterfaceIndex, True, 'TUdpSocket.JoinMulticastGroup');
end;

procedure TUdpSocket.LeaveMulticastGroup(const Group: TIPAddress; InterfaceIndex: Integer);
begin
  ChangeGroup(Group, InterfaceIndex, False, 'TUdpSocket.LeaveMulticastGroup');
end;

procedure TUdpSocket.Close;
begin
  if FHandle <> nil then
  begin
    FHandle.Close;
    FHandle := nil;
  end;
end;

function TUdpSocket.PollSource: TPollSource;
begin
  CheckOpen;
  Result := FHandle.PollSource;
end;

function TUdpSocket.PollPending(Events: TPollEvents): TPollEvents;
begin
  CheckOpen;
  Result := [];
end;

function TUdpSocket.OSHandle: TOSHandle;
begin
  CheckOpen;
  Result := FHandle.OSHandle;
end;

function TUdpSocket.DetachOSHandle: TOSHandle;
begin
  CheckOpen;
  Result := FHandle.DetachOSHandle;
  Close;
end;

function TUdpSocket.GetLocalEndPoint: TIPEndPoint;
begin
  CheckOpen;
  try
    Result := ToEndPoint(FHandle.LocalEndPoint);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

function TUdpSocket.GetOption(Which: Integer): Integer;
begin
  CheckOpen;
  try
    Result := FHandle.Option(Which);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

procedure TUdpSocket.SetOption(Which, Value: Integer);
begin
  CheckOpen;
  try
    FHandle.SetOption(Which, Value);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
end;

function TUdpSocket.GetBroadcast: Boolean;
begin
  Result := GetOption(OptionBroadcast) <> 0;
end;

procedure TUdpSocket.SetBroadcast(Value: Boolean);
begin
  SetOption(OptionBroadcast, Ord(Value));
end;

function TUdpSocket.GetTtl: Integer;
begin
  Result := GetOption(OptionTtl);
end;

procedure TUdpSocket.SetTtl(Value: Integer);
begin
  if (Value < 1) or (Value > 255) then
    raise EArgumentOutOfRangeException.Create('TUdpSocket.Ttl: the value must be from 1 to 255');
  SetOption(OptionTtl, Value);
end;

function TUdpSocket.GetMulticastTtl: Integer;
begin
  Result := GetOption(OptionMulticastTtl);
end;

procedure TUdpSocket.SetMulticastTtl(Value: Integer);
begin
  if (Value < 0) or (Value > 255) then
    raise EArgumentOutOfRangeException.Create(
      'TUdpSocket.MulticastTtl: the value must be from 0 to 255'
    );
  SetOption(OptionMulticastTtl, Value);
end;

function TUdpSocket.GetMulticastLoopback: Boolean;
begin
  Result := GetOption(OptionMulticastLoopback) <> 0;
end;

procedure TUdpSocket.SetMulticastLoopback(Value: Boolean);
begin
  SetOption(OptionMulticastLoopback, Ord(Value));
end;

function TUdpSocket.GetReadTimeout: Integer;
begin
  CheckOpen;
  Result := FReadTimeout;
end;

procedure TUdpSocket.SetReadTimeout(Value: Integer);
begin
  CheckOpen;
  if Value < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TUdpSocket.ReadTimeout: the timeout must be -1 or more'
    );
  FReadTimeout := Value;
end;

function TUdpSocket.GetWriteTimeout: Integer;
begin
  CheckOpen;
  Result := FWriteTimeout;
end;

procedure TUdpSocket.SetWriteTimeout(Value: Integer);
begin
  CheckOpen;
  if Value < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TUdpSocket.WriteTimeout: the timeout must be -1 or more'
    );
  FWriteTimeout := Value;
end;
