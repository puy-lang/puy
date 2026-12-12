unit System.NetEncoding;

interface

uses
  System.Classes,
  System.SysUtils;

{$I System.NetEncoding/TNetEncoding.Interface.inc}
{$I System.NetEncoding/TBase64Encoding.Interface.inc}
{$I System.NetEncoding/TURLEncoding.Interface.inc}
{$I System.NetEncoding/THTMLEncoding.Interface.inc}

implementation

uses
  System.Character;

{$I System.NetEncoding/TNetEncoding.Implementation.inc}
{$I System.NetEncoding/TBase64Encoding.Implementation.inc}
{$I System.NetEncoding/TURLEncoding.Implementation.inc}
{$I System.NetEncoding/THTMLEncoding.Implementation.inc}

finalization

  {$I System.NetEncoding/TNetEncoding.Finalization.inc}
end.
