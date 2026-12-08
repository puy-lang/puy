program TranslationsSystemLanguages;

// OS preferences are an array of nonempty tags using hyphens, without changing the language.
uses Puy.Translations;

begin
  TTranslations.DefaultLanguage := 'fr';
  var Languages: TArray<string> := TTranslations.SystemLanguages;
  var Valid := True;
  for var Tag in Languages do
    Valid := Valid and (Tag <> '') and (Pos('_', Tag) = 0);
  WriteLn(Valid);
  WriteLn(TTranslations.DefaultLanguage);
end.
