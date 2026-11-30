unit Puy.Net.HttpClient;

// The HTTP/1.1 client: THTTPClient sends a request over HTTP or HTTPS, directly or through an
// http:// proxy, and returns an IHTTPResponse, keeping the connections it can use again in a pool
// of its own and the cookies of the responses in a TCookieManager.

interface

uses
  System.SysUtils, System.Classes, Puy.Net.Http, Puy.Net.Tls;

{$I Puy.Net.HttpClient/TCookieManager.Interface.inc}
{$I Puy.Net.HttpClient/THTTPClient.Interface.inc}

implementation

uses
  System.Math, System.Diagnostics, System.Generics.Defaults, System.Generics.Collections, Puy.IO, Puy.Net.Sockets, Puy.Runtime, Puy.Tasks;

{$I Puy.Net.HttpClient/THTTPClient.Implementation.inc}
{$I Puy.Net.HttpClient/TCookieManager.Implementation.inc}

end.
