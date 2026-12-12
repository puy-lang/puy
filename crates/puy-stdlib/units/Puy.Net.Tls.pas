unit Puy.Net.Tls;

// TLS client and server streams over any TStream, with configurable peer trust.
// See docs/spec/stdlib/Puy.Net.Tls/README.md.

interface

uses
  Puy.IO,
  Puy.Net.Sockets,
  Puy.Net.Tls.Native,
  System.Classes,
  System.SysUtils;

{$I Puy.Net.Tls/ETlsError.Interface.inc}
{$I Puy.Net.Tls/TTlsTrust.Interface.inc}
{$I Puy.Net.Tls/TTlsStream.Interface.inc}

implementation

uses
  Puy.Tasks,
  System.IOUtils;

{$I Puy.Net.Tls/TTlsTrust.Implementation.inc}
{$I Puy.Net.Tls/TTlsStream.Implementation.inc}

end.
