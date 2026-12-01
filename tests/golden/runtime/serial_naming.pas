program SerialNaming;

// TSerialRules.ConvertName splits a name into words and joins them in each naming, as the table
// of the specification gives (snAsDeclared keeps the name).
uses Puy.Serialization;

begin
  var Names: TArray<string> := ['UserName', 'userName', 'HTTPServer', 'UserID', 'UserIDs',
    'Item2Name', 'Base64URL', 'IPv4Address', 'X', 'user_name', '__Total_', 'DatabaseURL',
    'URLs', 'IDsName', 'IDsx', 'aBCd', 'Item2Fa', 'Größe', 'ÄbcDef', 'a__b'];
  for var Name in Names do
    WriteLn(Name, ' | ', TSerialRules.ConvertName(Name, TSerialNaming.snAsDeclared), ' | ',
      TSerialRules.ConvertName(Name, TSerialNaming.snCamelCase), ' | ',
      TSerialRules.ConvertName(Name, TSerialNaming.snSnakeCase), ' | ',
      TSerialRules.ConvertName(Name, TSerialNaming.snKebabCase), ' | ',
      TSerialRules.ConvertName(Name, TSerialNaming.snUpperSnakeCase));
end.
