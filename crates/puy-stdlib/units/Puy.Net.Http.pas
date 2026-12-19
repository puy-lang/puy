unit Puy.Net.Http;

// HTTP message framing over TStream and RFC 3986 URI operations.

interface

uses
  System.Classes,
  System.SysUtils;

{$I Puy.Net.Http/HttpTypes.Interface.inc}
{$I Puy.Net.Http/HttpStreams.Interface.inc}
{$I Puy.Net.Http/TURI.Interface.inc}
{$I Puy.Net.Http/HttpDates.Interface.inc}

implementation

uses
  Puy.Net.Http.Native,
  Puy.Net.Sockets,
  Puy.Platform,
  System.Math,
  System.StrUtils;

{$I Puy.Net.Http/HttpTypes.Implementation.inc}
{$I Puy.Net.Http/HttpStreams.Implementation.inc}
{$I Puy.Net.Http/TURI.Implementation.inc}
{$I Puy.Net.Http/HttpDates.Implementation.inc}

end.
