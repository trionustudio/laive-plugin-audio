import { fmtDb, fmtLufs, meterRatio } from '../lib/format';
import type { ClientCommand, MeterFrame, MixerState } from '../types/mixer';
import { VFader } from './ui/VFader';

interface Props {
  mixer: MixerState;
  meters: MeterFrame | null;
  onCommand: (cmd: ClientCommand) => void;
}

export function MasterRail({ mixer, meters, onCommand }: Props) {
  const m = mixer.master;
  const set = (patch: Partial<typeof m>) =>
    onCommand({
      type: 'set_master',
      fader_db: m.fader_db,
      mute: m.mute,
      limiter_enabled: m.limiter_enabled,
      lip_sync_delay_ms: m.lip_sync_delay_ms,
      ...patch,
    });

  return (
    <aside className="master" aria-label="Master ST">
      <span className="master-title">Master ST</span>
      <div className="master-meters">
        <VFader label="Fader Master ST" value={m.fader_db} meterDb={meters?.master_l_db ?? -60} onChange={(db) => set({ fader_db: db })} />
        <div className="vu" aria-hidden="true">
          <div className="vu-fill" style={{ ['--lvl' as string]: `${meterRatio(meters?.master_r_db ?? -60) * 100}%` }} />
        </div>
      </div>
      <span className="readout big">{fmtDb(m.fader_db)} dB</span>
      <span className="readout">{fmtLufs(meters?.loudness.short_term_lufs ?? -60)} LUFS</span>
      <div className="master-flags">
        <button type="button" className="pill warn" aria-pressed={m.mute} onClick={() => set({ mute: !m.mute })}>
          Mute
        </button>
        <button type="button" className="pill" aria-pressed={m.limiter_enabled} onClick={() => set({ limiter_enabled: !m.limiter_enabled })}>
          Limiter
        </button>
      </div>
    </aside>
  );
}
