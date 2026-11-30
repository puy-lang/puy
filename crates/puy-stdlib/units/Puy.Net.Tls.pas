unit Puy.Net.Tls;

// TLS client and server streams over any TStream, with configurable peer trust.
// See docs/spec/stdlib/Puy.Net.Tls/README.md.

interface

uses
  System.SysUtils, System.Classes, Puy.IO, Puy.Net.Sockets, Puy.Net.Tls.Native;

{$I Puy.Net.Tls/ETlsError.Interface.inc}
{$I Puy.Net.Tls/TTlsTrust.Interface.inc}
{$I Puy.Net.Tls/TTlsStream.Interface.inc}

implementation

uses
  System.IOUtils, Puy.Tasks;

{$I Puy.Net.Tls/TTlsTrust.Implementation.inc}
{$I Puy.Net.Tls/TTlsStream.Implementation.inc}

end.
