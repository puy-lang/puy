program ListenAnyPortFree;

// A socket on port 0 never gets a port that a socket of the other kind holds: a socket bound to
// the unspecified IPv6 address takes IPv4 too, so the IPv4 peers of the port would reach the
// wrong socket. macOS handed such ports out.
uses
  System.SysUtils, Puy.Net.Sockets;

const
  Held = 100;
  // More than the 16384 ports that macOS hands out in turn, so that its turn comes back to
  // the held ones. Linux picks ports at random and needs no turn.
  Tries = 20000;

var
  Used: array of Boolean;

function TcpPort(const Dual: Boolean; out Listener: TTcpListener): Word;
begin
  if Dual then
    Listener := TTcpListener.Listen(0)
  else
    Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Result := Listener.LocalEndPoint.Port;
end;

function UdpPort(const Dual: Boolean; out Socket: TUdpSocket): Word;
begin
  if Dual then
    Socket := TUdpSocket.Bind(0)
  else
    Socket := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  Result := Socket.LocalEndPoint.Port;
end;

// Holds sockets of one kind (dual-stack or IPv4) and counts the ports of the other kind that
// clash with them.
procedure CheckTcp(const HeldDual: Boolean);
begin
  var Listeners: TArray<TTcpListener>;
  SetLength(Listeners, Held);
  for var I := 0 to Held - 1 do
    Used[TcpPort(HeldDual, Listeners[I])] := True;
  var Clashes := 0;
  for var I := 1 to Tries do
  begin
    var Listener: TTcpListener;
    if Used[TcpPort(not HeldDual, Listener)] then
      Inc(Clashes);
    Listener.Close;
  end;
  WriteLn('TCP, held dual-stack ', HeldDual, ': ', Clashes, ' clashes');
  for var I := 0 to Held - 1 do
  begin
    Used[Listeners[I].LocalEndPoint.Port] := False;
    Listeners[I].Close;
  end;
end;

procedure CheckUdp(const HeldDual: Boolean);
begin
  var Sockets: TArray<TUdpSocket>;
  SetLength(Sockets, Held);
  for var I := 0 to Held - 1 do
    Used[UdpPort(HeldDual, Sockets[I])] := True;
  var Clashes := 0;
  for var I := 1 to Tries do
  begin
    var Socket: TUdpSocket;
    if Used[UdpPort(not HeldDual, Socket)] then
      Inc(Clashes);
    Socket.Close;
  end;
  WriteLn('UDP, held dual-stack ', HeldDual, ': ', Clashes, ' clashes');
  for var I := 0 to Held - 1 do
  begin
    Used[Sockets[I].LocalEndPoint.Port] := False;
    Sockets[I].Close;
  end;
end;

begin
  SetLength(Used, 65536);
  CheckTcp(False);
  CheckTcp(True);
  CheckUdp(False);
  CheckUdp(True);
end.
