unit Puy.CommandLine;

// The arguments of a program as a typed value (docs/spec/stdlib/Puy.CommandLine/README.md): the
// members of a record or class, read through the typed conversion of Puy.Serialization from
// GNU-style arguments, with the help, the version and the errors written from the attributes.
// The shape of the arguments (names, which take a value, the help) is read with RTTI; the values
// go into the value through the code the compiler generates for SerialRead<T>.
//
// Split as System.Math: Name.Interface.inc holds the declarations and Name.Implementation.inc
// the bodies of one group, read only when a program names one of them.

interface

uses
  Puy.Serialization,
  System.Rtti,
  System.SysUtils;

{$I Puy.CommandLine/Attributes.Interface.inc}
{$I Puy.CommandLine/TCommandLine.Interface.inc}

implementation

uses
  System.Math;

{$I Puy.CommandLine/Attributes.Implementation.inc}
{$I Puy.CommandLine/TCommandLineDef.Implementation.inc}
{$I Puy.CommandLine/TCommandLine.Implementation.inc}

end.
