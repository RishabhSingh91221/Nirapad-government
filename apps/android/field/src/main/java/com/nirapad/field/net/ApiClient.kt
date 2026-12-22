package com.nirapad.field.net

import com.nirapad.field.BuildConfig
import com.nirapad.field.app.SessionStore
import okhttp3.OkHttpClient
import retrofit2.Retrofit
import retrofit2.converter.gson.GsonConverterFactory

/**
 * One HTTP stack for the whole app. Every request declares itself native, and carries the
 * bearer token and CSRF token whenever a session exists.
 */
object ApiClient {
    private val client: OkHttpClient by lazy {
        OkHttpClient.Builder()
            .addInterceptor { chain ->
                val builder = chain.request().newBuilder()
                    .header("x-nirapad-client", "native")
                SessionStore.session?.let { s ->
                    builder.header("Authorization", "Bearer ${s.token}")
                    builder.header("x-csrf-token", s.csrfToken)
                }
                chain.proceed(builder.build())
            }
            .build()
    }

    val retrofit: Retrofit by lazy {
        Retrofit.Builder()
            .baseUrl(BuildConfig.API_BASE_URL)
            .client(client)
            .addConverterFactory(GsonConverterFactory.create())
            .build()
    }

    val auth: AuthApi by lazy { retrofit.create(AuthApi::class.java) }
    val sync: SyncApi by lazy { retrofit.create(SyncApi::class.java) }
    val tasks: TaskApi by lazy { retrofit.create(TaskApi::class.java) }
    val operations: com.nirapad.field.ops.OperationsApi by lazy {
        retrofit.create(com.nirapad.field.ops.OperationsApi::class.java)
    }
}
