unit Puy.Net.Sockets;

// Typed IP addresses, host name resolution, the network interfaces, TCP streams and listeners, UDP
// sockets, Unix domain sockets, and the dialers of TCP and Unix domain sockets.
// See docs/spec/stdlib/Puy.Net.Sockets/README.md.

interface

uses
  Puy.IO,
  Puy.Net.Sockets.Native,
  System.Classes,
  System.SysUtils;

{$I Puy.Net.Sockets/TIPAddress.Interface.inc}
{$I Puy.Net.Sockets/TDns.Interface.inc}
{$I Puy.Net.Sockets/TIPEndPoint.Interface.inc}
{$I Puy.Net.Sockets/TNetworkInterface.Interface.inc}
{$I Puy.Net.Sockets/TTcpClient.Interface.inc}
{$I Puy.Net.Sockets/TTcpListener.Interface.inc}
{$I Puy.Net.Sockets/TUdpSocket.Interface.inc}
{$I Puy.Net.Sockets/TUnixClient.Interface.inc}
{$I Puy.Net.Sockets/TUnixListener.Interface.inc}
{$I Puy.Net.Sockets/TTcpDialer.Interface.inc}
{$I Puy.Net.Sockets/TUnixDialer.Interface.inc}

implementation

uses
  Puy.Tasks;

{$I Puy.Net.Sockets/TIPAddress.Implementation.inc}
{$I Puy.Net.Sockets/TDns.Implementation.inc}
{$I Puy.Net.Sockets/TIPEndPoint.Implementation.inc}
{$I Puy.Net.Sockets/TNetworkInterface.Implementation.inc}
{$I Puy.Net.Sockets/TTcpClient.Implementation.inc}
{$I Puy.Net.Sockets/TTcpListener.Implementation.inc}
{$I Puy.Net.Sockets/TUdpSocket.Implementation.inc}
{$I Puy.Net.Sockets/TUnixClient.Implementation.inc}
{$I Puy.Net.Sockets/TUnixListener.Implementation.inc}
{$I Puy.Net.Sockets/TTcpDialer.Implementation.inc}
{$I Puy.Net.Sockets/TUnixDialer.Implementation.inc}

end.
