program Lists;

function Describe(
  const AFirstParameter: Integer;
  const ASecondParameter: string;
  Extra: Boolean
): string; overload; inline;
begin
  // A list that does not fit breaks one item to a line, and the closing bracket returns
  Result := Format(
    'first=%d second=%s extra=%s and some more text',
    [AFirstParameter, ASecondParameter, Extra]
  );
  // A line break the author wrote inside a list breaks it all
  Log(
    AFirstParameter,
    ASecondParameter
  );
  Log(
    AFirstParameter,
    ASecondParameter
  );
  // A comment inside a list
  Log(
    AFirstParameter, // the first
    ASecondParameter
  );
  // The inner list breaks only when it still does not fit
  WriteLn(
    DescribeTheValue(AFirstParameterValue, ASecondParameterValue),
    AnotherFunction(Arg3, Arg4)
  );
  Values := [
    AFirstParameterValue,
    ASecondParameterValue,
    AThirdParameterValue,
    AFourthParameterValue
  ];
  // Lists that fit stay on one line
  Short := Max(1, 2) + Table[1, 2];
end;

procedure Configure(const AFirstParameter: Integer; const ASecondParameter: string); overload;
    inline; deprecated 'use Setup with the options record instead';
begin
end;

begin
end.
