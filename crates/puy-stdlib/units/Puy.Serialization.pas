unit Puy.Serialization;

// The typed conversion that every data format shares (docs/spec/stdlib/Puy.Serialization/
// README.md): the writer TSerialWriter and the reader TSerialReader that a format implements,
// the options, the errors, the attributes that steer the conversion, and the rules (names,
// strings of dates and durations) kept in one place for the code the compiler generates and the
// path through RTTI.
//
// Split as System.Math: Name.Interface.inc holds the declarations and Name.Implementation.inc
// the bodies of one group, read only when a program names one of them.

interface

uses
  System.Rtti,
  System.SysUtils;

type
  TSerialFormat = (
    sfJson,
    sfToml,
    sfCsv,
    sfEnv,
    sfXml,
    sfData,
    sfCommandLine,
    sfCbor,
    sfYaml,
    sfOther
  );
  TSerialShape = (ssNested, ssArray, ssMap, ssNull, ssJsonValue);
  TSerialShapes = set of TSerialShape;
  TSerialNaming = (snAsDeclared, snCamelCase, snSnakeCase, snKebabCase, snUpperSnakeCase);
  TSerialUnknownKeys = (ukIgnore, ukError);
  TSerialDuplicateKeys = (sdError, sdLastWins);
  TSerialKind = (skNull, skBoolean, skNumber, skString, skObject, skArray);

  // The value whose fields are all zero is the default setting.
  TSerialOptions = record
    Naming: TSerialNaming;
    UnknownKeys: TSerialUnknownKeys;
    DuplicateKeys: TSerialDuplicateKeys;
    CaseInsensitiveKeys: Boolean;
    OmitDefaults: Boolean;
    FloatSpecials: Boolean;
    LargeIntegersAsString: Boolean;
    // The spaces of one level of indentation for the formats that indent (0 or less: none)
    Indent: Integer;
    // The deepest nesting a writer or reader accepts (0 or less: 512)
    MaxDepth: Integer;
    // The errors a reader collects before it stops (0 or less: 100)
    MaxErrors: Integer;
    class function Default: TSerialOptions; static;
  end;

{$I Puy.Serialization/Errors.Interface.inc}
{$I Puy.Serialization/TSerialWriter.Interface.inc}
{$I Puy.Serialization/TSerialReader.Interface.inc}
{$I Puy.Serialization/TSerialRecorder.Interface.inc}
{$I Puy.Serialization/TSerialRules.Interface.inc}
{$I Puy.Serialization/Attributes.Interface.inc}
{$I Puy.Serialization/TSerialHooks.Interface.inc}
{$I Puy.Serialization/TSerialGen.Interface.inc}
{$I Puy.Serialization/TSerialRtti.Interface.inc}

implementation

uses
  System.DateUtils,
  System.Math;

class function TSerialOptions.Default: TSerialOptions;
begin
  Result := System.Default(TSerialOptions);
end;

{$I Puy.Serialization/Errors.Implementation.inc}
{$I Puy.Serialization/TSerialRules.Implementation.inc}
{$I Puy.Serialization/TSerialWriter.Implementation.inc}
{$I Puy.Serialization/TSerialReader.Implementation.inc}
{$I Puy.Serialization/TSerialRecorder.Implementation.inc}
{$I Puy.Serialization/Attributes.Implementation.inc}
{$I Puy.Serialization/TSerialHooks.Implementation.inc}
{$I Puy.Serialization/TSerialGen.Implementation.inc}
{$I Puy.Serialization/TSerialRtti.Implementation.inc}

end.
