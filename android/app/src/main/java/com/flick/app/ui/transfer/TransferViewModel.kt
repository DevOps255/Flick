package com.flick.app.ui.transfer

import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.navigation.toRoute
import com.flick.app.core.PeerDiscovery
import com.flick.app.core.TransferProgress
import com.flick.app.data.SendSelection
import com.flick.app.data.TransferManager
import com.flick.app.ui.TransferRoute
import dagger.hilt.android.lifecycle.HiltViewModel
import javax.inject.Inject
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

data class TransferUiState(
    /** One entry per recipient. */
    val progress: List<TransferProgress> = emptyList(),
    val error: String? = null,
)

/**
 * Starts the send and shows it. The send itself runs in [TransferManager],
 * so leaving the screen does not stop it. [cancel] does.
 */
@HiltViewModel
class TransferViewModel @Inject constructor(
    savedStateHandle: SavedStateHandle,
    discovery: PeerDiscovery,
    private val manager: TransferManager,
    selection: SendSelection,
) : ViewModel() {

    private val peerIds = savedStateHandle.toRoute<TransferRoute>().peerIds.split(",").filter { it.isNotBlank() }
    private val error = MutableStateFlow<String?>(null)

    val state: StateFlow<TransferUiState> = combine(manager.state, error) { progress, message ->
        TransferUiState(progress, message)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), TransferUiState())

    init {
        manager.reset()
        viewModelScope.launch {
            // The link may still be forming when the phones have just met, so wait until ready.
            val nearby = withTimeoutOrNull(READY_WAIT_MS) {
                discovery.peers.first { list -> peerIds.all { id -> list.firstOrNull { it.id == id }?.ready == true } }
            }
            if (nearby == null) {
                error.value = "Connection timed out. Ensure Wi-Fi is active on both devices."
                return@launch
            }
            val peers = peerIds.mapNotNull { id -> nearby.firstOrNull { it.id == id && it.ready } }
            val files = selection.files.value
            when {
                peers.isEmpty() -> error.value = "Target device is not ready."
                files.isEmpty() -> error.value = "No file selected."
                else -> manager.start(peers, files)
            }
        }
    }

    fun cancel() = manager.cancel()

    private companion object {
        /** How long a send waits for the link of a phone that was just paired. */
        const val READY_WAIT_MS = 10_000L
    }
}
