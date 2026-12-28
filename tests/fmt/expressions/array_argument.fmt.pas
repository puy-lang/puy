program ArrayArgument;
begin
  // The brackets of a call around a single array stay on its lines
  View := Column([
    Text(FFailure, TLabelRole.Error).Name('Failure'),
    Button('Retry').OnClick(Load).Name('Retry')
  ]).Gap(8).Visible(Failed);
  Log([
    First,
    Second
  ]);
  // Arrays inside each other
  View := Column([
    Row([Button('Save').OnClick(Save), Button('Cancel').OnClick(Cancel)]),
    Row([Text(FFailure), Text(FStatus)])
  ]);
  // An index is not a call
  Value := Table[
    [FirstParameterValue, SecondParameterValue, ThirdParameterValue, FourthParameterValue, Fifth]
  ];
  // Line breaks between the two brackets are dropped
  Log([
    First,
    Second
  ]);
  Log([First, Second]);
  // With another argument the array is an item of the list
  Log(
    'some message that is long',
    [FirstParameterValue, SecondParameterValue, ThirdParameterValue, Fourth]
  );
  // A comment between the brackets keeps the list of the call
  Log( // why
    [First, Second]
  );
  Log(
    [First, Second] // why
  );
  // Only the array itself, not an expression that starts with one
  Log(
    [FirstParameterValue, SecondParameterValue, ThirdParameterValue] +
        [FourthParameterValue, FifthParameterValue]
  );
end.
