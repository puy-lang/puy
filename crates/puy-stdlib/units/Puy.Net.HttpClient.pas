unit Puy.Net.HttpClient;

// The HTTP/1.1 client: THTTPClient sends a request over HTTP or HTTPS, directly or through an
// http:// proxy, and returns an IHTTPResponse, keeping the connections it can use again in a pool
// of its own and the cookies of the responses in a TCookieManager.

interface

uses
  Puy.Net.Http,
  Puy.Net.Tls,
  System.Classes,
  System.SysUtils;

{$I Puy.Net.HttpClient/TCookieManager.Interface.inc}
{$I Puy.Net.HttpClient/THTTPClient.Interface.inc}

implementation

uses
  Puy.IO,
  Puy.Net.Sockets,
  Puy.Runtime,
  Puy.Tasks,
  System.Diagnostics,
  System.Generics.Collections,
  System.Generics.Defaults,
  System.Math;

{$I Puy.Net.HttpClient/THTTPClient.Implementation.inc}
{$I Puy.Net.HttpClient/TCookieManager.Implementation.inc}

end.
