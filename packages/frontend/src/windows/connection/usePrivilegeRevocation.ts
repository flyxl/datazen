import { driverCommands } from '../../commands/driver';
import { useConfirmDialog } from '../../hooks/useConfirmDialog';
import { useI18n } from '../../hooks/useI18n';

export type PrivilegeRevokeMode = 'table' | 'legacy' | null;

interface Options {
  dbSessionId: string;
  database?: string | null;
  mode: PrivilegeRevokeMode;
  onRefresh: () => void;
  setActionError: (error: string | null) => void;
}

export function usePrivilegeRevocation({
  dbSessionId,
  database,
  mode,
  onRefresh,
  setActionError,
}: Options) {
  const { t } = useI18n();
  const [confirmRevoke, revokeDialog] = useConfirmDialog();

  async function revoke(
    grantee: string,
    privileges: string[],
    objectName: string,
    schema?: string,
  ) {
    if (!mode || (mode === 'table' && (!schema || !objectName || privileges.length !== 1))) {
      return;
    }
    const object =
      mode === 'table'
        ? `${database ? `${database} · ` : ''}${schema}.${objectName}`
        : objectName || t('privileges.currentDb');
    const confirmed = await confirmRevoke({
      title: t('privileges.revokePrivilege'),
      message: t('privileges.confirmRevoke', {
        privilege: privileges.length === 1 ? privileges[0] : t('privileges.allPrivileges'),
        user: grantee,
        object,
      }),
      confirmLabel: t('privileges.revokePrivilege'),
      kind: 'warning',
    });
    if (!confirmed) return;
    setActionError(null);
    try {
      await driverCommands.execute({
        dbSessionId,
        database: database ?? null,
        ...(mode === 'table'
          ? {
              command: 'revoke_table_privilege',
              input: { username: grantee, schema, table: objectName, privilege: privileges[0] },
            }
          : {
              command: 'revoke_privileges',
              input: { username: grantee, database: objectName, privileges },
            }),
      });
      onRefresh();
    } catch (error) {
      setActionError(error instanceof Error ? error.message : String(error));
    }
  }
  return { revoke, revokeDialog };
}
