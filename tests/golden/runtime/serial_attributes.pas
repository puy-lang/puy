program SerialAttributes;

// The attribute classes of Puy.Serialization keep their arguments as read-only properties, and
// can be written on the declarations they are meant for.
uses Puy.Serialization;

type
  TShape = class
  end;
  TCircle = class;
  TSquare = class;

  [SerialAsOrdinal]
  TLevel = (Small, Big);

  [SerialNaming(TSerialNaming.snCamelCase)]
  [DenyUnknownKeys]
  [SerialOmitDefault]
  TUser = record
    [SerialName('user_name')] [JsonName('userName')] [TomlName('user-name')]
    [CsvName('USER')] [EnvName('USER_NAME')] [XmlName('name')] [YamlName('yaml')]
    UserName: string;
    [Required] Id: Int64;
    [SerialIgnore] Cache: string;
    [SerialOmitDefault] [SerialAsOrdinal] Kind: TLevel;
  end;

  [SerialSubtypes(TCircle, TSquare)]
  [SerialTypeKey('kind')]
  [SerialTypeName('shape')]
  TBase = class(TShape)
  end;
  TCircle = class(TBase)
  end;
  TSquare = class(TBase)
  end;

begin
  WriteLn(SerialNameAttribute.Create('a').Name, ' ', JsonNameAttribute.Create('b').Name, ' ',
    TomlNameAttribute.Create('c').Name, ' ', CsvNameAttribute.Create('d').Name, ' ',
    EnvNameAttribute.Create('e').Name, ' ', XmlNameAttribute.Create('f').Name, ' ',
    YamlNameAttribute.Create('g').Name, ' [',
    SerialNameAttribute.Create('').Name, ']');
  WriteLn(Ord(SerialNamingAttribute.Create(TSerialNaming.snKebabCase).Naming), ' ',
    SerialTypeKeyAttribute.Create('kind').Key, ' ', SerialTypeNameAttribute.Create('circle').Name);
  var Subtypes := SerialSubtypesAttribute.Create(TCircle, nil, TSquare);
  Write(Length(Subtypes.Types));
  for var C in Subtypes.Types do
    Write(' ', C.ClassName);
  WriteLn;
  Subtypes := SerialSubtypesAttribute.Create(TCircle, TSquare, TShape, TCircle, TSquare, TShape,
    TCircle, TSquare);
  WriteLn(Length(Subtypes.Types), ' ', Subtypes.Types[7].ClassName);
  WriteLn(SerialIgnoreAttribute.Create.ClassName, ' ', RequiredAttribute.Create.ClassName, ' ',
    SerialOmitDefaultAttribute.Create.ClassName, ' ', DenyUnknownKeysAttribute.Create.ClassName,
    ' ', SerialAsOrdinalAttribute.Create.ClassName);
  var U := Default(TUser);
  U.UserName := 'a';
  WriteLn(U.UserName, ' ', Ord(TLevel.Big), ' ', TBase.ClassName);
  var Options := TSerialOptions.Default;
  WriteLn(Ord(Options.Naming), ' ', Ord(Options.UnknownKeys), ' ', Ord(Options.DuplicateKeys), ' ',
    Options.CaseInsensitiveKeys, ' ', Options.OmitDefaults, ' ', Options.FloatSpecials, ' ',
    Options.LargeIntegersAsString, ' ', Options.Indent, ' ', Options.MaxDepth, ' ',
    Options.MaxErrors);
end.
