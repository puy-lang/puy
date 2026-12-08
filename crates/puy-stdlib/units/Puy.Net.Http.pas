unit Puy.Net.Http;

// HTTP message framing over TStream and RFC 3986 URI operations.

interface

uses
  System.SysUtils, System.Classes;

{$I Puy.Net.Http/HttpTypes.Interface.inc}
{$I Puy.Net.Http/HttpStreams.Interface.inc}
{$I Puy.Net.Http/TURI.Interface.inc}

implementation

uses
  System.Math, System.StrUtils, Puy.Net.Sockets, Puy.Net.Http.Native;

{$I Puy.Net.Http/HttpTypes.Implementation.inc}
{$I Puy.Net.Http/HttpStreams.Implementation.inc}
{$I Puy.Net.Http/TURI.Implementation.inc}

end.
