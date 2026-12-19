unit Puy.Net.Tls;

// TLS client and server streams over any TStream, with configurable peer trust, and the TLS
// layers of dialers and listeners.
// See docs/spec/stdlib/Puy.Net.Tls/README.md.

interface

uses
  Puy.IO,
  Puy.Net.Sockets,
  Puy.Net.Tls.Native,
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

{$I Puy.Net.Tls/ETlsError.Interface.inc}
{$I Puy.Net.Tls/TTlsTrust.Interface.inc}
{$I Puy.Net.Tls/TTlsStream.Interface.inc}
{$I Puy.Net.Tls/TTlsDialer.Interface.inc}
{$I Puy.Net.Tls/TTlsListener.Interface.inc}

implementation

uses
  System.IOUtils;

{$I Puy.Net.Tls/TTlsTrust.Implementation.inc}
{$I Puy.Net.Tls/TTlsStream.Implementation.inc}
{$I Puy.Net.Tls/TTlsDialer.Implementation.inc}
{$I Puy.Net.Tls/TTlsListener.Implementation.inc}

end.
