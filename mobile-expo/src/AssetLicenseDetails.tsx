import { useState } from 'react';
import { Text, View } from 'react-native';
import { monaspaceLicense, unicodeLicense } from './assetLicenses';
import { Button } from './components';
import { styles as s } from './theme';

export function AssetLicenseDetails() {
  const [open, setOpen] = useState(false);
  return (
    <View style={s.section}>
      <Button quiet expanded={open} onPress={() => setOpen(!open)}>
        {open ? 'Hide font and Unicode licenses' : 'Show font and Unicode licenses'}
      </Button>
      {open && (
        <>
          <Text accessibilityRole="header" style={s.subheading}>
            Monaspace Neon
          </Text>
          <Text selectable style={s.text}>{monaspaceLicense}</Text>
          <Text accessibilityRole="header" style={s.subheading}>
            Unicode data
          </Text>
          <Text selectable style={s.text}>{unicodeLicense}</Text>
        </>
      )}
    </View>
  );
}
