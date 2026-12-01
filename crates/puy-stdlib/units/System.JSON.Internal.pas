unit System.JSON.Internal;

// Shared implementation of the reader and writer.

interface

uses
  System.JSON.Types;

{$I System.JSON.Internal/JsonSyntax.Interface.inc}

implementation

uses
  System.SysUtils;

{$I System.JSON.Internal/JsonSyntax.Implementation.inc}

end.
