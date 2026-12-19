unit Puy.Net.HttpClient;

// The HTTP/1.1 client: THTTPClient sends a request over HTTP or HTTPS, directly, through an
// http:// proxy, or over a custom dialer. It returns an IHTTPResponse, keeping connections in a pool
// of its own and the cookies of the responses in a TCookieManager. THttpProxyDialer makes the
// tunnel through an http:// proxy for other protocols (a WebSocket).

interface

uses
  Puy.IO,
  Puy.Net.Http,
  Puy.Net.Tls,
  System.Classes,
  System.SysUtils;

{$I Puy.Net.HttpClient/TCookieManager.Interface.inc}
{$I Puy.Net.HttpClient/THTTPClient.Interface.inc}
{$I Puy.Net.HttpClient/THttpProxyDialer.Interface.inc}

implementation

uses
  Puy.Net.HttpClient.Native,
  Puy.Net.Sockets,
  Puy.Runtime,
  Puy.Tasks,
  System.Diagnostics,
  System.Generics.Collections,
  System.Generics.Defaults,
  System.Math;

{$I Puy.Net.HttpClient/THTTPClient.Implementation.inc}
{$I Puy.Net.HttpClient/TSenderExchange.Implementation.inc}
{$I Puy.Net.HttpClient/THttpProxyDialer.Implementation.inc}
{$I Puy.Net.HttpClient/TCookieManager.Implementation.inc}

end.
