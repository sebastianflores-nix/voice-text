import { getCurrentWindow } from '@tauri-apps/api/window';

import './styles.css';
import { OverlayController } from './views/overlayApp';
import { SettingsController } from './views/settingsApp';
import { FloatingButtonController } from './views/floatingButton';

const appRoot = document.querySelector<HTMLElement>('#app');

if (!appRoot) {
  throw new Error('App root not found.');
}

const currentWindow = getCurrentWindow();

if (currentWindow.label === 'settings') {
  document.body.style.overflowY = 'auto';
  const controller = new SettingsController(appRoot);
  void controller.init();
} else if (currentWindow.label === 'floating') {
  document.body.style.overflow = 'hidden';
  const controller = new FloatingButtonController(appRoot);
  void controller.init();
} else {
  document.body.style.overflow = 'hidden';
  const controller = new OverlayController(appRoot);
  void controller.init();
}
