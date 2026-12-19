program Languages;

// The language tags of the host are `navigator.languages` (the runner runs with
// LANG=ja_JP.UTF-8, which Node follows; docs/design/wasm.md 4.5).

uses Puy.Translations;

begin
  for var Tag in TTranslations.SystemLanguages do
    WriteLn(Tag);
end.
