import type { ImageAddon } from "@xterm/addon-image";
import type { Terminal } from "@xterm/xterm";

const TRANSFER_BYTES = 8 * 1024 * 1024;

// The pinned image addon has no public hook for Kitty placement deletion.
// Keep this adapter local to the handler owned by one terminal. The opaque
// image object includes format and dimensions as well as the original Blob.
interface KittyImage {
  id: number;
  data: Blob;
}

interface KittyHandler {
  _handleDelete(command: { deleteSelector?: string; id?: number }): boolean;
  _kittyStorage: {
    images: ReadonlyMap<number, KittyImage>;
    kittyIdToStorageId: ReadonlyMap<number, number>;
    storeImage(id: number, image: KittyImage): void;
    deleteById(id: number): void;
  };
}

function preserveKittyPlacements(addon: ImageAddon, term: Terminal): void {
  const handlers = (addon as unknown as { _handlers?: Map<string, KittyHandler> })._handlers;
  const kitty = handlers?.get("kitty");
  const storage = kitty?._kittyStorage;
  if (!kitty?._handleDelete || !storage?.storeImage || !storage.deleteById
    || !storage.images || !storage.kittyIdToStorageId) return;

  const remove = kitty._handleDelete.bind(kitty);
  kitty._handleDelete = (command) => {
    // Codex moves a preview with d=i followed by a=p, without uploading it
    // again. The addon treats d=i like d=I and drops the underlying data.
    // Let it dispose the old bitmap and markers, then restore only the Blob.
    const selector = command.deleteSelector ?? "a";
    const saved: KittyImage[] = [];
    if (selector === "i" && command.id !== undefined) {
      const image = storage.images.get(command.id);
      if (image) saved.push(image);
    } else if (selector === "a") {
      for (const image of storage.images.values()) saved.push(image);
    }
    const handled = remove(command);
    for (const image of saved) storage.storeImage(image.id, image);

    // Detached payloads do not count toward the decoded bitmap cache.
    // Bound them separately, retaining the most recently detached first.
    if (saved.length) {
      let remaining = TRANSFER_BYTES;
      for (const image of Array.from(storage.images.values()).reverse()) {
        if (storage.kittyIdToStorageId.has(image.id)) continue;
        if (image.data.size > remaining) storage.deleteById(image.id);
        else remaining -= image.data.size;
      }
    }
    // A delete may arrive without any text touching the old image rows.
    term.refresh(0, term.rows - 1);
    return handled;
  };
}

export function installTerminalImages(term: Terminal, Addon: typeof ImageAddon): void {
  const images = new Addon({
    enableSizeReports: false, // The broker answers DA1 and viewport queries.
    showPlaceholder: false, // Deleted or evicted tiles must never cover text.
    pixelLimit: 4 * 1024 * 1024,
    storageLimit: 24,
    sixelSizeLimit: TRANSFER_BYTES,
    iipSizeLimit: TRANSFER_BYTES,
    kittySizeLimit: TRANSFER_BYTES,
  });
  term.loadAddon(images);
  preserveKittyPlacements(images, term);
  // Replacing an ID or evicting an image also invalidates rows outside the
  // new placement. xterm coalesces these refreshes with the current frame.
  images.onImageAdded(() => term.refresh(0, term.rows - 1));
}
